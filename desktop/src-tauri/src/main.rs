//! The desktop app: installs a small Linux system (with Wine and our server) and runs it.
//! What differs is in windows.rs (the system lives in WSL) and linux.rs (it runs in a bubblewrap sandbox).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg_attr(windows, path = "windows.rs")]
#[cfg_attr(not(windows), path = "linux.rs")]
mod system;
mod lock;

use lock::{Lock, Now};
use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::ManagerExt;
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

/// The Linux system this app needs, as written by wsl/build-root.sh. 2: Wine 11.
const SYSTEM: &str = "2";
/// The page turns this into an explanation and a way to choose another port.
const PORT_IN_USE: &str = "PORT_IN_USE";
/// The page turns this into the admin sign-in.
const LOCKED: &str = "LOCKED";
/// A rough allowance for what the installer can't measure: Tally with its Wine files.
const TALLY_BYTES: u64 = 1_000_000_000;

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

/// wsl.exe writes UTF-16 unless it is new enough to know WSL_UTF8.
fn decode(bytes: &[u8]) -> String {
    if bytes.len() > 1 && bytes[1] == 0 {
        let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        return String::from_utf16_lossy(&units);
    }
    String::from_utf8_lossy(bytes).into_owned()
}

// ---- The lock ----

/// The second part is held while a password is checked, so that tries can't run side by side.
#[derive(Default)]
struct Gate(Mutex<Lock>, Mutex<()>);

#[derive(Serialize)]
struct GateView {
    locked: bool,
    /// Who unlocked it.
    name: String,
    has_admin: bool,
}

/// `fresh`: don't rely on an earlier "no". A "yes" stays true, because the last admin can't be removed.
fn has_admin(app: &AppHandle, fresh: bool) -> Answer<bool> {
    let known = app.state::<Gate>().0.lock().unwrap().has_admin;
    match known {
        Some(true) => return Ok(true),
        Some(false) if !fresh => return Ok(false),
        _ => {}
    }
    if !system::installed(app) {
        return Ok(false);
    }
    let found = list_users(app)?.as_array().is_some_and(|all| all.iter().any(|user| user["admin"] == true));
    app.state::<Gate>().0.lock().unwrap().has_admin = Some(found);
    Ok(found)
}

/// Every command that changes something, or shows something private, starts with this.
/// Hiding buttons in the page is only for looks.
fn guard(app: &AppHandle) -> Answer<()> {
    {
        let state = app.state::<Gate>();
        let (mut lock, now) = (state.0.lock().unwrap(), Now::read());
        if lock.admin(now).is_some() {
            lock.touch(now);
            return Ok(());
        }
    }
    if has_admin(app, true)? {
        return Err(LOCKED.into());
    }
    Ok(())
}

/// Whether to hide private things. If in doubt, yes.
fn is_locked(app: &AppHandle) -> bool {
    let unlocked = app.state::<Gate>().0.lock().unwrap().admin(Now::read()).is_some();
    !unlocked && has_admin(app, false).unwrap_or(true)
}

fn lock_window(app: &AppHandle) {
    app.state::<Gate>().0.lock().unwrap().lock();
    let _ = app.emit("locked", ());
}

#[tauri::command(async)]
fn gate(app: AppHandle) -> Answer<GateView> {
    let has_admin = has_admin(&app, false)?;
    let name = app.state::<Gate>().0.lock().unwrap().admin(Now::read()).unwrap_or_default().to_string();
    Ok(GateView { locked: has_admin && name.is_empty(), name, has_admin })
}

/// Any admin may unlock. Returns "ok", or "code" when the authenticator code is needed too.
#[tauri::command(async)]
fn unlock(app: AppHandle, name: String, password: String, code: String) -> Answer<&'static str> {
    check_name(&name)?;
    let state = app.state::<Gate>();
    let _one_at_a_time = state.1.lock().unwrap();
    if let Some(seconds) = state.0.lock().unwrap().wait(Now::read()) {
        return Err(format!("Too many wrong tries. Try again in {seconds} seconds."));
    }
    let said = user_command(&app, &["check", &name], &format!("{password}\n{code}"))?;
    let wrong = match said.as_str() {
        "ok" => {
            let mut lock = state.0.lock().unwrap();
            lock.has_admin = Some(true);
            lock.unlock(&name, Now::read());
            return Ok("ok");
        }
        "code" if code.is_empty() => return Ok("code"),
        "code" => "That code didn't match. Type the newest one, and check the clocks of the phone and this computer.",
        "staff" => "Only an admin can unlock this app.",
        _ => "Wrong name or password.",
    };
    state.0.lock().unwrap().failed(Now::read());
    Err(wrong.into())
}

#[tauri::command(async)]
fn lock(app: AppHandle) {
    lock_window(&app);
}

/// The page reports typing and clicks, but not its own regular questions.
#[tauri::command(async)]
fn touch(app: AppHandle) {
    app.state::<Gate>().0.lock().unwrap().touch(Now::read());
}

// ---- One-time setup ----

fn step(app: &AppHandle, message: &str) {
    let _ = app.emit("step", message);
}

/// Unpack the system's .tar.xz into `to` as a plain .tar. `progress` gets the bytes written so far.
fn unpack(packed: &Path, to: &mut impl Write, mut progress: impl FnMut(u64)) -> std::io::Result<()> {
    let mut from = lzma_rust2::XzReader::new(BufReader::with_capacity(1 << 20, File::open(packed)?), false);
    let (mut buffer, mut done) = (vec![0; 1 << 20], 0);
    loop {
        let size = from.read(&mut buffer)?;
        if size == 0 {
            return to.flush();
        }
        to.write_all(&buffer[..size])?;
        done += size as u64;
        progress(done);
    }
}

/// Shows how far unpacking is, up to `share` of the progress bar.
fn unpacking(app: &AppHandle, total: u64, share: f64) -> impl FnMut(u64) + '_ {
    let mut shown = 0;
    move |done| {
        let percent = done * 100 / total.max(1);
        if percent > shown {
            shown = percent;
            let _ = app.emit("progress", (percent as f64 / 100.0).min(0.99) * share);
        }
    }
}

fn system_bytes(app: &AppHandle) -> u64 {
    let bundle = bundled(app, "bundle.json").ok().and_then(|p| fs::read(p).ok());
    bundle.and_then(|b| serde_json::from_slice::<Bundle>(&b).ok()).map_or(0, |b| b.installed_bytes)
}

fn free_bytes(app: &AppHandle) -> u64 {
    app.path().local_data_dir().ok().and_then(|dir| fs4::available_space(dir).ok()).unwrap_or(0)
}

/// Returns "ok", or "restart" when Windows has to restart first. `replace` is the user's consent to
/// replace an outdated server. On Windows that deletes the Tally and users in it.
#[tauri::command(async)]
fn setup(app: AppHandle, settings: Settings, replace: bool) -> Answer<String> {
    guard(&app)?;
    let mut settings = settings;
    let saved = read_settings(&app)?;
    let asked = saved.asked_for_wsl;
    settings.asked_for_wsl = asked;
    // On Windows the users, and their codes, go with the old server.
    settings.share = saved.share && (system::KEEPS_USERS || !replace);
    check(&settings)?;
    save_settings(&app, &settings)?;
    if system::installed(&app) {
        if !system::outdated(&app) {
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
        system::remove()?;
        if !system::KEEPS_USERS {
            *app.state::<Gate>().0.lock().unwrap() = Lock::default();
        }
    }
    if free_bytes(&app) < system::need_bytes(&app) {
        return Err("There isn't enough free space on this drive.".into());
    }
    system::install(&app, settings, asked)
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
    system::push_code(app)?;

    let log_path = app.path().app_data_dir().map_err(text)?.join("server.log");
    let log = File::create(&log_path).map_err(text)?;
    let mut child = system::anywhere(app, Some(settings))?
        .arg("serve")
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
    Err(system::explain(format!("The server did not start. If this keeps happening, try another port in Settings.\n{said}")))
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
        system::terminate(&mut child);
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
    let mut child = system::anywhere(app, None)?
        .arg("tunnel")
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
                system::kill(&mut child);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

#[tauri::command(async)]
fn link(app: AppHandle) -> Link {
    let mut link = app.state::<Tunnel>().1.lock().unwrap().clone();
    link.connected = link.since.is_some_and(|since| since.elapsed() > SETTLE);
    if is_locked(&app) {
        link.url.clear();
    }
    link
}

#[tauri::command(async)]
fn set_share(app: AppHandle, on: bool) -> Answer<()> {
    guard(&app)?;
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
    let mut settings = read_settings(&app)?;
    if is_locked(&app) {
        settings.tunnel_token.clear();
    }
    let installed = system::installed(&app);
    Ok(Overview {
        installed,
        outdated: installed && system::outdated(&app),
        waiting_for_restart: settings.asked_for_wsl && !installed,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        need_bytes: if installed { 0 } else { system::need_bytes(&app) },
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

/// Anyone may start the server, but without an admin it starts with the saved settings.
#[tauri::command(async)]
fn start(app: AppHandle, mut settings: Settings) -> Answer<()> {
    let saved = read_settings(&app)?;
    if guard(&app).is_err() {
        return start_server(&app, &saved);
    }
    settings.share = saved.share;
    check(&settings)?;
    save_settings(&app, &settings)?;
    start_server(&app, &settings)
}

#[tauri::command(async)]
fn stop(app: AppHandle) -> Answer<()> {
    guard(&app)?;
    stop_server(&app);
    Ok(())
}

/// `anywhere user ...` inside the server.
fn user_command(app: &AppHandle, args: &[&str], password: &str) -> Answer<String> {
    system::push_code(app)?;
    let mut child = system::anywhere(app, None)?
        .arg("user")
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

fn list_users(app: &AppHandle) -> Answer<serde_json::Value> {
    serde_json::from_str(&user_command(app, &["list", "--json"], "")?).map_err(text)
}

#[tauri::command(async)]
fn users(app: AppHandle) -> Answer<serde_json::Value> {
    guard(&app)?;
    list_users(&app)
}

#[tauri::command(async)]
fn add_user(app: AppHandle, name: String, password: String, admin: bool) -> Answer<String> {
    guard(&app)?;
    check_name(&name)?;
    let mut args = vec!["add", name.as_str()];
    if admin {
        args.push("--admin");
    }
    let done = user_command(&app, &args, &password)?;
    if admin {
        // Whoever makes the first admin knows that password, so don't ask for it again right away.
        let state = app.state::<Gate>();
        let mut lock = state.0.lock().unwrap();
        if lock.has_admin != Some(true) {
            lock.has_admin = Some(true);
            lock.unlock(&name, Now::read());
        }
    }
    Ok(done)
}

/// An admin who lost that role, or was deleted, can't go on.
fn lock_out(app: &AppHandle, name: &str) {
    let own = app.state::<Gate>().0.lock().unwrap().admin(Now::read()) == Some(name);
    if own {
        lock_window(app);
    }
}

/// An empty password keeps the present one. Codes are only turned off here: `confirm_key` turns them on.
#[tauri::command(async)]
fn edit_user(app: AppHandle, name: String, password: String, admin: bool, two_factor: bool) -> Answer<String> {
    guard(&app)?;
    check_name(&name)?;
    let mut args = vec!["edit", name.as_str()];
    args.push(if admin { "--admin" } else { "--no-admin" });
    if !two_factor {
        args.push("--no-2fa");
    }
    if !password.is_empty() {
        args.push("--password");
    }
    let done = user_command(&app, &args, &password)?;
    if !admin {
        lock_out(&app, &name);
    }
    Ok(done)
}

/// A key for an authenticator app, with its QR code. Made here, so it never leaves this computer.
#[tauri::command(async)]
fn new_key(app: AppHandle, name: String) -> Answer<serde_json::Value> {
    guard(&app)?;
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
    guard(&app)?;
    check_name(&name)?;
    if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err("Type the 6 digits that the app shows.".into());
    }
    user_command(&app, &["confirm", &name], &format!("{key} {code}"))
}

#[tauri::command(async)]
fn remove_user(app: AppHandle, name: String) -> Answer<String> {
    guard(&app)?;
    check_name(&name)?;
    let done = user_command(&app, &["remove", &name], "")?;
    lock_out(&app, &name);
    Ok(done)
}

// ---- Small helpers for the page ----


#[tauri::command(async)]
fn open_browser(port: u16) -> Answer<()> {
    system::open(&format!("http://localhost:{port}"))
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
    system::open(link)
}

#[tauri::command(async)]
fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command(async)]
fn open_folder(app: AppHandle, path: String) -> Answer<()> {
    guard(&app)?;
    if !Path::new(&path).is_absolute() {
        return Err("Use a full folder path.".into());
    }
    fs::create_dir_all(&path).map_err(text)?;
    system::open(&path)
}

#[tauri::command(async)]
fn pick_folder(app: AppHandle) -> Option<String> {
    let folder = app.dialog().file().blocking_pick_folder()?;
    folder.into_path().ok().map(|p| p.to_string_lossy().into_owned())
}

/// Copy Tally's setup .exe into the installer folder. The newest one there is the one that runs.
#[tauri::command(async)]
fn pick_tally(app: AppHandle, folder: String) -> Answer<Option<String>> {
    guard(&app)?;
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
    guard(&app)?;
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
            if guard(&app).is_err() {
                show(&app);
                let _ = app.emit("unlock-to-quit", ());
                return;
            }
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

/// For desktops that show no tray icon.
#[tauri::command(async)]
fn quit_app(app: AppHandle) {
    quit(&app);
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
        .manage(Gate::default())
        .invoke_handler(tauri::generate_handler![
            overview, gate, unlock, lock, touch, setup, system::restart_windows, quit_app, running, start, stop, link, set_share, new_key, confirm_key, free_port, users, add_user, edit_user,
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

            // Started when the user signed in: begin serving quietly. Setup that isn't finished needs the window.
            let app = app.handle().clone();
            let background = std::env::args().any(|a| a == "--background");
            std::thread::spawn(move || {
                let ready = system::installed(&app) && !system::outdated(&app);
                if !background || !ready {
                    show(&app);
                }
                if ready {
                    // An app update brings the packed system again; it is only needed for a first setup.
                    // On Linux it belongs to the package, and other people on this computer may need it.
                    if cfg!(windows) {
                        if let Ok(packed) = bundled(&app, "system.tar.xz") {
                            let _ = fs::remove_file(packed);
                        }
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
                lock_window(window.app_handle());
            }
        })
        .run(tauri::generate_context!())
        .expect("could not start the app");
}
