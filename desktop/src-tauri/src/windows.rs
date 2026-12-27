//! Windows: the server's Linux system lives in WSL, the Linux support that comes from Microsoft.

use std::fs::{self, File};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Mutex;
use std::time::Duration;

use tauri::{AppHandle, Emitter};
use tauri_plugin_autostart::ManagerExt;

use crate::{
    bundled, decode, disk_dir, save_settings, step, system_bytes, text, unpack, unpacking, Answer, Settings, SYSTEM,
    TALLY_BYTES,
};

const DISTRO: &str = "BooksAnywhere";
/// A rough allowance for WSL itself.
const WSL_BYTES: u64 = 500_000_000;
/// The part of the progress bar for unpacking; the rest is for WSL.
const UNPACKING: f64 = 0.3;
/// Replacing the system deletes the Tally and the users in it.
pub const KEEPS_USERS: bool = false;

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

/// Open a link or a folder with the program Windows has for it.
pub fn open(target: &str) -> Answer<()> {
    tauri_plugin_opener::open_url(target, None::<&str>).map_err(text)
}

pub fn installed(_app: &AppHandle) -> bool {
    wsl(&["--list", "--quiet"], None).is_ok_and(|list| list.lines().any(|line| line.trim() == DISTRO))
}

/// An earlier app version installed a system that this one can't use.
pub fn outdated(_app: &AppHandle) -> bool {
    let read = ["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "cat", "/etc/anywhere-system"];
    wsl(&read, None).map_or(true, |found| found.trim() != SYSTEM)
}

/// The `anywhere` command inside the server. It connects the folders in the settings by itself.
pub fn anywhere(_app: &AppHandle, _settings: Option<&Settings>) -> Answer<Command> {
    let mut command = quiet("wsl.exe");
    command.args(["-d", DISTRO, "-u", "root", "--cd", "/", "--exec", "/usr/local/bin/anywhere"]);
    Ok(command)
}

/// The server's own code comes with the app, so updating the app never touches Tally or Wine.
pub fn push_code(app: &AppHandle) -> Answer<()> {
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

/// For when closing its standard input didn't stop the server.
pub fn terminate(_server: &mut Child) {
    let _ = wsl(&["--terminate", DISTRO], None);
}

pub fn kill(child: &mut Child) {
    let _ = child.kill();
}

// ---- One-time setup ----

pub fn remove() -> Answer<()> {
    wsl(&["--unregister", DISTRO], None).map(|_| ())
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
    let total = system_bytes(app).max(1);
    // Not every WSL can read .xz files, so give it a plain .tar.
    let unpacked = File::create(&plain).and_then(|mut tar| {
        unpack(&system, &mut tar, unpacking(app, total, UNPACKING))?;
        tar.sync_all()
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

pub fn explain(error: String) -> String {
    let virtualization = ["0x80370102", "0x80370114", "HCS_E_HYPERV_NOT_INSTALLED", "HCS_E_SERVICE_NOT_AVAILABLE"];
    if virtualization.iter().any(|code| error.contains(code)) {
        return format!(
            "Virtualization is turned off on this PC. Turn it on in the BIOS (called Intel VT-x, AMD-V or SVM), \
             then open this app again.\n\n{error}"
        );
    }
    error
}

pub fn need_bytes(app: &AppHandle) -> u64 {
    let missing = if wsl(&["--version"], None).is_ok() { 0 } else { WSL_BYTES };
    // Twice: during setup there is the unpacked .tar and the server made from it.
    2 * system_bytes(app) + TALLY_BYTES + missing
}

/// Returns "ok", or "restart" when Windows has to restart first.
pub fn install(app: &AppHandle, mut settings: Settings, asked: bool) -> Answer<String> {
    let missing = wsl(&["--version"], None).is_err();
    if missing {
        step(app, "Turning on WSL. Allow it when Windows asks, then wait for the black window to finish…");
        turn_on_wsl()?;
    }
    step(app, "Installing the server. This takes a few minutes…");
    match import(app) {
        Ok(()) => {
            // Free the space of the packed copy. Running the installer again brings it back.
            let _ = fs::remove_file(bundled(app, "system.tar.xz")?);
            settings.asked_for_wsl = false;
            save_settings(app, &settings)?;
            let _ = app.autolaunch().enable();
            Ok("ok".into())
        }
        Err(error) if asked => Err(explain(error)),
        Err(error) => {
            if !missing {
                if explain(error.clone()) == error && !error.contains("0x8") {
                    return Err(error);
                }
                step(app, "Turning on a Windows feature. Windows will ask for permission…");
                turn_on_wsl()?;
            }
            settings.asked_for_wsl = true;
            save_settings(app, &settings)?;
            // So that setup carries on by itself after the restart.
            let _ = app.autolaunch().enable();
            Ok("restart".into())
        }
    }
}

#[tauri::command(async)]
pub fn restart_windows() -> Answer<()> {
    quiet("shutdown.exe").args(["/r", "/t", "0"]).spawn().map(|_| ()).map_err(text)
}
