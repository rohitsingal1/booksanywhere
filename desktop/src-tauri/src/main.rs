//! Windows app: installs a small Linux system (with Wine and our server) in WSL and runs it.
//! Everything it needs is in the installer, except WSL itself, which comes from Microsoft.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const DISTRO: &str = "BooksAnywhere";
/// The Linux system this app needs, as written by wsl/build-root.sh. 2: Wine 11.
const SYSTEM: &str = "2";
/// The page turns this into an explanation and a way to choose another port.
const PORT_IN_USE: &str = "PORT_IN_USE";
/// Rough allowances for what the installer can't measure: Tally with its Wine files, and WSL.
const TALLY_BYTES: u64 = 1_000_000_000;
const WSL_BYTES: u64 = 500_000_000;
/// The part of the progress bar for unpacking; the rest is for WSL.
const UNPACKING: f64 = 0.3;

type Answer<T> = Result<T, String>;

/// The running server. Dropping its standard input asks it to stop.
#[derive(Default)]
struct Server(Mutex<Option<Child>>);

#[derive(Serialize, Deserialize, Clone)]
struct Settings {
    data_dir: String,
    exports_dir: String,
    installer_dir: String,
    max_sessions: u32,
    port: u16,
    tunnel_token: String,
    /// Set once Windows was asked to turn on WSL, so that we ask for a restart only once.
    #[serde(default)]
    asked_for_wsl: bool,
    /// "Access from anywhere" is switched on.
    #[serde(default)]
    share: bool,
}

#[derive(Deserialize)]
struct Bundle {
    installed_bytes: u64,
}

#[derive(Serialize)]
struct Overview {
    settings: Settings,
    installed: bool,
    outdated: bool,
    waiting_for_restart: bool,
    autostart: bool,
    need_bytes: u64,
    free_bytes: u64,
}

fn text<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ---- Files ----

fn settings_file(app: &AppHandle) -> Answer<PathBuf> {
    Ok(app.path().app_data_dir().map_err(text)?.join("settings.json"))
}

fn read_settings(app: &AppHandle) -> Answer<Settings> {
    if let Ok(bytes) = fs::read(settings_file(app)?) {
        return serde_json::from_slice(&bytes).map_err(text);
    }
    // Not in Documents: OneDrive often syncs that, which is bad for open company files.
    let base = app.path().home_dir().map_err(text)?.join("BooksAnywhere");
    let dir = |name: &str| base.join(name).to_string_lossy().into_owned();
    Ok(Settings {
        data_dir: dir("data"),
        exports_dir: dir("exports"),
        installer_dir: dir("installer"),
        max_sessions: 1,
        port: 8080,
        tunnel_token: String::new(),
        asked_for_wsl: false,
        share: false,
    })
}

fn save_settings(app: &AppHandle, s: &Settings) -> Answer<()> {
    let path = settings_file(app)?;
    fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(text)?;
    fs::write(path, serde_json::to_vec_pretty(s).map_err(text)?).map_err(text)
}

/// Not inside the app's own folders: the uninstaller can delete those.
fn disk_dir(app: &AppHandle) -> Answer<PathBuf> {
    Ok(app.path().local_data_dir().map_err(text)?.join("BooksAnywhere-server"))
}

fn bundled(app: &AppHandle, name: &str) -> Answer<PathBuf> {
    Ok(app.path().resource_dir().map_err(text)?.join("bundle").join(name))
}

// ---- Running wsl.exe ----

fn quiet(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("WSL_UTF8", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    command
}

/// wsl.exe writes UTF-16 unless it is new enough to know WSL_UTF8.
fn decode(bytes: &[u8]) -> String {
    if bytes.len() > 1 && bytes[1] == 0 {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

fn wsl(args: &[&str], input: Option<Stdio>) -> Answer<String> {
    let out = quiet("wsl.exe")
        .args(args)
        .stdin(input.unwrap_or_else(Stdio::null))
        .output()
        .map_err(|e| format!("wsl.exe: {e}"))?;
    let said = format!("{}{}", decode(&out.stdout), decode(&out.stderr)).trim().to_string();
    if out.status.success() {
        Ok(said)
    } else {
        Err(if said.is_empty() { format!("wsl.exe stopped with {}", out.status) } else { said })
    }
}

fn installed() -> bool {
    wsl(&["--list", "--quiet"], None).is_ok_and(|list| list.lines().any(|line| line.trim() == DISTRO))
}

/// An earlier app version installed a system that this one can't use.
fn outdated() -> bool {
    let read = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "cat", "/etc/anywhere-system"];
    wsl(&read, None).map_or(true, |found| found.trim() != SYSTEM)
}

// ---- One-time setup ----

fn step(app: &AppHandle, message: &str) {
    let _ = app.emit("step", message);
}

/// Windows shows its own administrator prompt here.
fn turn_on_wsl() -> Answer<()> {
    let script = "$p = Start-Process cmd.exe -Verb RunAs -Wait -PassThru -ArgumentList \
                  '/c title BooksAnywhere: turning on WSL & wsl.exe --install --no-distribution & wsl.exe --update'; exit 0";
    let done = quiet("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &format!("$ErrorActionPreference='Stop'; {script}")])
        .stdin(Stdio::null())
        .output()
        .map_err(text)?;
    if done.status.success() {
        Ok(())
    } else {
        Err("Windows didn't allow the change. Try again and choose Yes when Windows asks.".into())
    }
}

/// Not every WSL can read .xz files, so give it a plain .tar. `progress` gets the bytes written so far.
fn unpack(packed: &Path, plain: &Path, mut progress: impl FnMut(u64)) -> std::io::Result<()> {
    let mut from = lzma_rust2::XzReader::new(BufReader::with_capacity(1 << 20, File::open(packed)?), false);
    let mut to = File::create(plain)?;
    let (mut buffer, mut done) = (vec![0; 1 << 20], 0);
    loop {
        let size = from.read(&mut buffer)?;
        if size == 0 {
            return to.sync_all();
        }
        to.write_all(&buffer[..size])?;
        done += size as u64;
        progress(done);
    }
}

fn import(app: &AppHandle) -> Answer<()> {
    let system = bundled(app, "system.tar.xz")?;
    if !system.exists() {
        return Err("The server files are missing. Run the BooksAnywhere installer again.".into());
    }
    let disk = disk_dir(app)?;
    if disk.join("ext4.vhdx").exists() {
        return Err(format!(
            "There is already a server disk in {}, but Windows doesn't list it. Move that folder away, then try again.",
            disk.display()
        ));
    }
    fs::create_dir_all(&disk).map_err(text)?;
    let plain = disk.with_extension("tar");
    let (total, mut shown) = (system_bytes(app).max(1), 0);
    let unpacked = unpack(&system, &plain, |done| {
        let percent = done * 100 / total;
        if percent > shown {
            shown = percent;
            let _ = app.emit("progress", percent as f64 / 100.0 * UNPACKING);
        }
    });
    let result = unpacked.map_err(|e| format!("The server files could not be unpacked: {e}")).and_then(|()| {
        import_tar(app, &disk, &plain, total)
    });
    let _ = fs::remove_file(&plain);
    result
}

fn import_tar(app: &AppHandle, disk: &Path, plain: &Path, total: u64) -> Answer<()> {
    // wsl.exe reports no progress, so watch the server's disk grow towards its known size.
    let file = disk.join("ext4.vhdx");
    let (done, finished) = mpsc::channel::<()>();
    let watcher = app.clone();
    let watch = std::thread::spawn(move || {
        while finished.recv_timeout(Duration::from_millis(500)) == Err(RecvTimeoutError::Timeout) {
            let size = fs::metadata(&file).map_or(0, |m| m.len());
            let _ = watcher.emit("progress", (UNPACKING + (1.0 - UNPACKING) * size as f64 / total as f64).min(0.99));
        }
    });
    let (disk, plain) = (disk.to_string_lossy(), plain.to_string_lossy());
    let result = wsl(&["--import", DISTRO, &disk, &plain, "--version", "2"], None).map(|_| ());
    drop(done);
    let _ = watch.join();
    result
}

fn explain(error: String) -> String {
    let virtualization = ["0x80370102", "0x80370114", "HCS_E_HYPERV_NOT_INSTALLED", "HCS_E_SERVICE_NOT_AVAILABLE"];
    if virtualization.iter().any(|code| error.contains(code)) {
        return format!(
            "Virtualization is turned off on this PC. Turn it on in the BIOS (called Intel VT-x, AMD-V or SVM), \
             then open this app again.\n\n{error}"
        );
    }
    error
}

fn system_bytes(app: &AppHandle) -> u64 {
    let bundle = bundled(app, "bundle.json").ok().and_then(|p| fs::read(p).ok());
    bundle.and_then(|b| serde_json::from_slice::<Bundle>(&b).ok()).map_or(0, |b| b.installed_bytes)
}

fn need_bytes(app: &AppHandle) -> u64 {
    let missing = if wsl(&["--version"], None).is_ok() { 0 } else { WSL_BYTES };
    // Twice: during setup there is the unpacked .tar and the server made from it.
    2 * system_bytes(app) + TALLY_BYTES + missing
}

fn free_bytes(app: &AppHandle) -> u64 {
    app.path().local_data_dir().ok().and_then(|dir| fs4::available_space(dir).ok()).unwrap_or(0)
}

/// Returns "ok", or "restart" when Windows has to restart first. `replace` is the user's consent to
/// delete an outdated server, with the Tally and users in it.
#[tauri::command(async)]
fn setup(app: AppHandle, settings: Settings, replace: bool) -> Answer<String> {
    let mut settings = settings;
    let saved = read_settings(&app)?;
    let asked = saved.asked_for_wsl;
    settings.asked_for_wsl = asked;
    settings.share = saved.share && !replace; // the users, and their codes, go with the old server
    check(&settings)?;
    save_settings(&app, &settings)?;
    if installed() {
        if !outdated() {
            return Ok("ok".into());
        }
        if !replace {
            return Err("The server has to be replaced first.".into());
        }
        if !bundled(&app, "system.tar.xz")?.exists() {
            return Err("The new server files are missing. Run the BooksAnywhere installer again.".into());
        }
        step(&app, "Removing the old server…");
        stop_server(&app);
        wsl(&["--unregister", DISTRO], None)?;
    }
    if free_bytes(&app) < need_bytes(&app) {
        return Err("There isn't enough free space on this drive.".into());
    }
    let missing = wsl(&["--version"], None).is_err();
    if missing {
        step(&app, "Turning on WSL. Allow it when Windows asks, then wait for the black window to finish…");
        turn_on_wsl()?;
    }
    step(&app, "Installing the server. This takes a few minutes…");
    match import(&app) {
        Ok(()) => {
            // Free the space of the packed copy. Running the installer again brings it back.
            let _ = fs::remove_file(bundled(&app, "system.tar.xz")?);
            settings.asked_for_wsl = false;
            save_settings(&app, &settings)?;
            let _ = app.autolaunch().enable();
            Ok("ok".into())
        }
        Err(error) if asked => Err(explain(error)),
        Err(error) => {
            if !missing {
                if explain(error.clone()) == error && !error.contains("0x8") {
                    return Err(error);
                }
                step(&app, "Turning on a Windows feature. Windows will ask for permission…");
                turn_on_wsl()?;
            }
            settings.asked_for_wsl = true;
            save_settings(&app, &settings)?;
            // So that setup carries on by itself after the restart.
            let _ = app.autolaunch().enable();
            Ok("restart".into())
        }
    }
}

#[tauri::command(async)]
fn restart_windows() -> Answer<()> {
    quiet("shutdown.exe").args(["/r", "/t", "0"]).spawn().map(|_| ()).map_err(text)
}

// ---- The server ----

fn check(s: &Settings) -> Answer<()> {
    for dir in [&s.data_dir, &s.exports_dir, &s.installer_dir] {
        if !Path::new(dir).is_absolute() {
            return Err(format!("Use a full folder path, not \"{dir}\"."));
        }
        fs::create_dir_all(dir).map_err(|e| format!("{dir}: {e}"))?;
    }
    if s.port < 1024 || s.max_sessions == 0 {
        return Err("Check the port (1024 or higher) and the number of people.".into());
    }
    Ok(())
}

fn healthy(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let wait = Duration::from_secs(2);
    let Ok(mut stream) = TcpStream::connect_timeout(&address, wait) else { return false };
    let _ = stream.set_read_timeout(Some(wait));
    let request = "GET /healthz HTTP/1.0\r\nHost: localhost\r\n\r\n";
    let mut reply = [0u8; 12];
    stream.write_all(request.as_bytes()).is_ok() && stream.read_exact(&mut reply).is_ok() && reply.ends_with(b"200")
}

/// Also false for ports that Windows keeps for itself.
fn port_is_free(port: u16) -> bool {
    TcpListener::bind(("127.0.0.1", port)).is_ok()
}

#[tauri::command(async)]
fn free_port(after: u16) -> Option<u16> {
    (after.max(1024)..u16::MAX).skip(1).take(500).find(|port| port_is_free(*port))
}

/// The server's own code comes with the app, so updating the app never touches Tally or Wine.
fn push_code(app: &AppHandle) -> Answer<()> {
    static DONE: Mutex<bool> = Mutex::new(false);
    let mut done = DONE.lock().unwrap();
    if !*done {
        let code = File::open(bundled(app, "server.tar")?).map_err(text)?;
        let unpack = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "tar", "-xf", "-", "-C", "/app"];
        wsl(&unpack, Some(code.into()))?;
        *done = true;
    }
    Ok(())
}

fn alive(app: &AppHandle) -> bool {
    let state = app.state::<Server>();
    let mut server = state.0.lock().unwrap();
    server.as_mut().is_some_and(|child| matches!(child.try_wait(), Ok(None)))
}

fn start_server(app: &AppHandle, settings: &Settings) -> Answer<()> {
    if alive(app) {
        return Ok(());
    }
    if !port_is_free(settings.port) {
        return Err(PORT_IN_USE.into());
    }
    push_code(app)?;

    let log_path = app.path().app_data_dir().map_err(text)?.join("server.log");
    let log = File::create(&log_path).map_err(text)?;
    let mut child = quiet("wsl.exe")
        .args(["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/usr/local/bin/anywhere", "serve"])
        .stdin(Stdio::piped())
        .stdout(log.try_clone().map_err(text)?)
        .stderr(log)
        .spawn()
        .map_err(text)?;
    let mut line = serde_json::to_vec(settings).map_err(text)?;
    line.push(b'\n');
    if let Some(stdin) = child.stdin.as_mut() {
        stdin.write_all(&line).map_err(text)?;
    }
    *app.state::<Server>().0.lock().unwrap() = Some(child);

    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(60) {
        if healthy(settings.port) {
            if settings.share {
                // The server itself is fine without it, and the page shows what went wrong.
                let _ = start_tunnel(app, settings.port);
            }
            return Ok(());
        }
        if !alive(app) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let said = fs::read(&log_path).map(|b| decode(&b)).unwrap_or_default();
    stop_server(app);
    if said.to_lowercase().contains("address already in use") {
        return Err(PORT_IN_USE.into());
    }
    Err(explain(format!("The server did not start. If this keeps happening, try another port in Settings.\n{said}")))
}

fn stop_server(app: &AppHandle) {
    stop_tunnel(app);
    let child = app.state::<Server>().0.lock().unwrap().take();
    if let Some(mut child) = child {
        drop(child.stdin.take()); // the server sees this and closes down properly
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = wsl(&["--terminate", DISTRO], None);
        let _ = child.wait();
    }
}

// ---- Access from anywhere ----

/// Cloudflare's program, running next to the server. Turning it on or off never disturbs Tally.
#[derive(Default)]
struct Tunnel(Mutex<Option<Child>>, Mutex<Link>);

#[derive(Default, Clone, Serialize)]
struct Link {
    on: bool,
    url: String,
    connected: bool,
    error: String,
    #[serde(skip)]
    since: Option<Instant>,
}

/// A new address takes a few seconds to be known everywhere. Whoever opens it before that gets
/// "not found", and their computer remembers that for a while. So show it only after this time.
const SETTLE: Duration = Duration::from_secs(15);

fn find_url(line: &str) -> Option<String> {
    let start = line.find("https://")?;
    let url: String = line[start..].chars().take_while(|c| !c.is_whitespace() && *c != '|').collect();
    let host = url.strip_prefix("https://")?;
    let words = host.strip_suffix(".trycloudflare.com")?;
    let good = !words.is_empty() && words != "api" && words.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    good.then_some(url)
}

fn start_tunnel(app: &AppHandle, port: u16) -> Answer<()> {
    stop_tunnel(app);
    let mut child = quiet("wsl.exe")
        .args(["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/usr/local/bin/anywhere", "tunnel"])
        .arg(port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(text)?;
    let id = child.id();
    let out = child.stdout.take().ok_or("no output from the tunnel program")?;
    let state = app.state::<Tunnel>();
    *state.1.lock().unwrap() = Link { on: true, ..Link::default() };
    *state.0.lock().unwrap() = Some(child);
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<Tunnel>();
        // Ignore a program that has been replaced or switched off meanwhile.
        let current = || state.0.lock().unwrap().as_ref().is_some_and(|child| child.id() == id);
        let mut last = String::new();
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if !current() {
                continue; // keep reading, so that it can finish
            }
            let mut link = state.1.lock().unwrap();
            if let Some(url) = find_url(&line) {
                link.url = url;
            }
            if line.contains("Registered tunnel connection") {
                link.since.get_or_insert_with(Instant::now);
            }
            if line.contains(" ERR ") {
                last = line;
            }
        }
        if current() {
            let error = format!("The connection to Cloudflare stopped. Check the internet, then switch it on again. {last}");
            *state.1.lock().unwrap() = Link { on: true, error, ..Link::default() };
        }
    });
    Ok(())
}

fn stop_tunnel(app: &AppHandle) {
    let state = app.state::<Tunnel>();
    let child = state.0.lock().unwrap().take();
    *state.1.lock().unwrap() = Link::default();
    if let Some(mut child) = child {
        drop(child.stdin.take());
        let began = Instant::now();
        while matches!(child.try_wait(), Ok(None)) {
            if began.elapsed() > Duration::from_secs(40) {
                let _ = child.kill();
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[tauri::command(async)]
fn link(app: AppHandle) -> Link {
    let mut link = app.state::<Tunnel>().1.lock().unwrap().clone();
    link.connected = link.since.is_some_and(|since| since.elapsed() > SETTLE);
    link
}

#[tauri::command(async)]
fn set_share(app: AppHandle, on: bool) -> Answer<()> {
    let mut settings = read_settings(&app)?;
    settings.share = on;
    save_settings(&app, &settings)?;
    if on {
        start_tunnel(&app, settings.port)
    } else {
        stop_tunnel(&app);
        Ok(())
    }
}

#[tauri::command(async)]
fn overview(app: AppHandle) -> Answer<Overview> {
    let settings = read_settings(&app)?;
    let installed = installed();
    Ok(Overview {
        installed,
        outdated: installed && outdated(),
        waiting_for_restart: settings.asked_for_wsl && !installed,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        need_bytes: if installed { 0 } else { need_bytes(&app) },
        free_bytes: free_bytes(&app),
        settings,
    })
}

#[tauri::command(async)]
fn running(app: AppHandle, port: u16) -> &'static str {
    match (alive(&app), healthy(port)) {
        (true, true) => "running",
        (true, false) => "starting",
        _ => "stopped",
    }
}

#[tauri::command(async)]
fn start(app: AppHandle, mut settings: Settings) -> Answer<()> {
    settings.share = read_settings(&app)?.share;
    check(&settings)?;
    save_settings(&app, &settings)?;
    start_server(&app, &settings)
}

#[tauri::command(async)]
fn stop(app: AppHandle) {
    stop_server(&app);
}

/// `anywhere user ...` inside the server.
fn user_command(app: &AppHandle, args: &[&str], password: &str) -> Answer<String> {
    push_code(app)?;
    let mut child = quiet("wsl.exe")
        .args(["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/usr/local/bin/anywhere", "user"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(text)?;
    if let Some(mut stdin) = child.stdin.take() {
        // A command that reads no password may already have closed its end.
        let _ = stdin.write_all(format!("{password}\n").as_bytes());
    }
    let out = child.wait_with_output().map_err(text)?;
    if out.status.success() {
        Ok(decode(&out.stdout).trim().to_string())
    } else {
        Err(format!("{}{}", decode(&out.stdout), decode(&out.stderr)).trim().to_string())
    }
}

fn check_name(name: &str) -> Answer<()> {
    let good = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_';
    if name.is_empty() || name.starts_with('-') || !name.chars().all(good) {
        return Err("User names may use a-z, 0-9, - and _ only.".into());
    }
    Ok(())
}

#[tauri::command(async)]
fn users(app: AppHandle) -> Answer<serde_json::Value> {
    serde_json::from_str(&user_command(&app, &["list", "--json"], "")?).map_err(text)
}

#[tauri::command(async)]
fn add_user(app: AppHandle, name: String, password: String, admin: bool) -> Answer<String> {
    check_name(&name)?;
    let mut args = vec!["add", name.as_str()];
    if admin {
        args.push("--admin");
    }
    user_command(&app, &args, &password)
}

/// An empty password keeps the present one. Codes are only turned off here: `confirm_key` turns them on.
#[tauri::command(async)]
fn edit_user(app: AppHandle, name: String, password: String, admin: bool, two_factor: bool) -> Answer<String> {
    check_name(&name)?;
    let mut args = vec!["edit", name.as_str()];
    args.push(if admin { "--admin" } else { "--no-admin" });
    if !two_factor {
        args.push("--no-2fa");
    }
    if !password.is_empty() {
        args.push("--password");
    }
    user_command(&app, &args, &password)
}

/// A key for an authenticator app, with its QR code. Made here, so it never leaves this computer.
#[tauri::command(async)]
fn new_key(app: AppHandle, name: String) -> Answer<serde_json::Value> {
    check_name(&name)?;
    let mut made: serde_json::Value =
        serde_json::from_str(&user_command(&app, &["key", &name], "")?).map_err(text)?;
    let code = qrcode::QrCode::new(made["link"].as_str().unwrap_or_default()).map_err(text)?;
    made["qr"] = code.render::<qrcode::render::svg::Color>().min_dimensions(240, 240).build().into();
    Ok(made)
}

/// Saves the key, if the code from the phone is right.
#[tauri::command(async)]
fn confirm_key(app: AppHandle, name: String, key: String, code: String) -> Answer<String> {
    check_name(&name)?;
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err("Type the 6 digits that the app shows.".into());
    }
    user_command(&app, &["confirm", &name], &format!("{key} {code}"))
}

#[tauri::command(async)]
fn remove_user(app: AppHandle, name: String) -> Answer<String> {
    check_name(&name)?;
    user_command(&app, &["remove", &name], "")
}

// ---- Small helpers for the page ----


#[tauri::command(async)]
fn open_browser(port: u16) -> Answer<()> {
    tauri_plugin_opener::open_url(format!("http://localhost:{port}"), None::<&str>).map_err(text)
}

/// Only these pages can be opened, whatever the page asks for.
#[tauri::command(async)]
fn open_link(name: String) -> Answer<()> {
    let link = match name.as_str() {
        "site" => "https://apps.ecombites.com/",
        "whatsapp" => "https://chat.whatsapp.com/JXnb4ZMEYtU5R2rZ6OZtVe",
        "email" => "mailto:exportnook@gmail.com?subject=BooksAnywhere",
        "exportnook" => "https://exportnook.com/",
        "github" => "https://github.com/rohitsingal1/booksanywhere",
        _ => return Err("Unknown link.".into()),
    };
    tauri_plugin_opener::open_url(link, None::<&str>).map_err(text)
}

#[tauri::command(async)]
fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command(async)]
fn open_folder(path: String) -> Answer<()> {
    if !Path::new(&path).is_absolute() {
        return Err("Use a full folder path.".into());
    }
    fs::create_dir_all(&path).map_err(text)?;
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(text)
}

#[tauri::command(async)]
fn pick_folder(app: AppHandle) -> Option<String> {
    let folder = app.dialog().file().blocking_pick_folder()?;
    folder.into_path().ok().map(|p| p.to_string_lossy().into_owned())
}

/// Copy Tally's setup .exe into the installer folder. The newest one there is the one that runs.
#[tauri::command(async)]
fn pick_tally(app: AppHandle, folder: String) -> Answer<Option<String>> {
    let Some(file) = app.dialog().file().add_filter("Tally installer", &["exe"]).blocking_pick_file() else {
        return Ok(None);
    };
    let from = file.into_path().map_err(text)?;
    let name = from.file_name().ok_or("Choose a file.")?.to_owned();
    let to = Path::new(&folder).join(&name);
    fs::create_dir_all(&folder).map_err(text)?;
    if from != to {
        // Written rather than copied, so that it counts as the newest.
        fs::write(&to, fs::read(&from).map_err(text)?).map_err(text)?;
    }
    Ok(Some(name.to_string_lossy().into_owned()))
}

#[tauri::command(async)]
fn set_autostart(app: AppHandle, on: bool) -> Answer<()> {
    let auto = app.autolaunch();
    if on { auto.enable() } else { auto.disable() }.map_err(text)
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn quit(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        if alive(&app) {
            let sure = app
                .dialog()
                .message("Quit Tally in every browser first. Anything not yet saved in Tally will be lost.")
                .title("Stop the server and quit?")
                .buttons(MessageDialogButtons::OkCancelCustom("Stop and quit".into(), "Keep running".into()))
                .blocking_show();
            if !sure {
                return;
            }
        }
        stop_server(&app);
        app.exit(0);
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec!["--background"]),
        ))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Server::default())
        .manage(Tunnel::default())
        .invoke_handler(tauri::generate_handler![
            overview, setup, restart_windows, running, start, stop, link, set_share, new_key, confirm_key, free_port, users, add_user, edit_user,
            remove_user, open_browser, open_link, version, open_folder, pick_folder, pick_tally, set_autostart
        ])
        .setup(|app| {
            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let leave = MenuItem::with_id(app, "quit", "Stop the server and quit", true, None::<&str>)?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("BooksAnywhere")
                .menu(&Menu::with_items(app, &[&open, &leave])?)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| if event.id() == "quit" { quit(app) } else { show(app) })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, .. } = event {
                        show(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // Started with Windows: begin serving quietly. Setup that isn't finished needs the window.
            let app = app.handle().clone();
            let background = std::env::args().any(|a| a == "--background");
            std::thread::spawn(move || {
                let ready = installed() && !outdated();
                if !background || !ready {
                    show(&app);
                }
                if ready {
                    // An app update brings the packed system again; it is only needed for a first setup.
                    if let Ok(packed) = bundled(&app, "system.tar.xz") {
                        let _ = fs::remove_file(packed);
                    }
                    if let Err(error) = read_settings(&app).and_then(|s| start_server(&app, &s)) {
                        show(&app);
                        let _ = app.emit("problem", error);
                    }
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the server running; the tray icon brings it back or quits.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start the app");
}
