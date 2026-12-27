//! Linux: the server's small Linux system runs in a bubblewrap sandbox, as the person who uses the app.
//! No Docker and no administrator rights. It sees only its own files and the three chosen folders.
//!
//! In ~/.local/share/BooksAnywhere-server: `root` is the system (replaceable), `home` has Tally, its
//! licence and the users (never touched by updates), `app` is the server's code.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;

use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

use crate::{bundled, decode, disk_dir, step, system_bytes, text, unpack, unpacking, Answer, Settings, SYSTEM, TALLY_BYTES};

pub const KEEPS_USERS: bool = true;

fn found_system(app: &AppHandle) -> Option<String> {
    fs::read_to_string(disk_dir(app).ok()?.join("root/etc/anywhere-system")).ok()
}

pub fn installed(app: &AppHandle) -> bool {
    found_system(app).is_some()
}

/// An earlier app version installed a system that this one can't use.
pub fn outdated(app: &AppHandle) -> bool {
    found_system(app).is_none_or(|found| found.trim() != SYSTEM)
}

/// A program of this computer. An AppImage points its own process to the libraries it brings along;
/// other programs must not get those, or they may not start.
fn program(name: &str) -> Command {
    let mut command = Command::new(name);
    if let Some(own) = std::env::var("APPDIR").ok().filter(|dir| !dir.is_empty()) {
        command.current_dir("/"); // not in the AppImage, which has to be free when the app quits
        for (key, value) in std::env::vars_os() {
            let Some(value) = value.to_str().filter(|value| value.contains(&own)) else { continue };
            let rest: Vec<_> = value.split(':').filter(|part| !part.is_empty() && !part.contains(&own)).collect();
            if rest.is_empty() {
                command.env_remove(key);
            } else {
                command.env(key, rest.join(":"));
            }
        }
    }
    command
}

/// Open a link or a folder with the program this desktop has for it.
pub fn open(target: &str) -> Answer<()> {
    let mut child = program("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("xdg-open: {e}"))?;
    // It reports a failure at once, but may otherwise run for as long as the browser does.
    for _ in 0..20 {
        match child.try_wait().map_err(text)? {
            Some(status) if status.success() => return Ok(()),
            Some(_) => return Err(format!("This computer has no program to open {target}")),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    std::thread::spawn(move || child.wait());
    Ok(())
}

// ---- The sandbox ----

/// Small files that the system needs and that must stay the same or fit this computer.
fn write_identity(dir: &Path) -> Answer<()> {
    // Tally's licence belongs to one machine, so make an identity once and then keep it.
    let id = dir.join("machine-id");
    if fs::read_to_string(&id).map_or(true, |old| old.trim().is_empty()) {
        let new = fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(text)?;
        fs::write(&id, new.replace('-', "")).map_err(text)?;
    }
    let mut hosts = fs::read_to_string("/etc/hosts").unwrap_or_default();
    hosts.push_str("\n127.0.0.1 localhost\n127.0.1.1 tally\n");
    fs::write(dir.join("hosts"), hosts).map_err(text)
}

/// The sandbox without a program to run. `settings` connects the three folders; only the server needs them.
fn sandbox(dir: &Path, root: &Path, settings: Option<&Settings>) -> Command {
    let mut command = program("bwrap");
    // Not --die-with-parent: it means the thread that started it, and the app's threads come and go.
    // The server stops when its standard input closes, which also happens if the app crashes.
    command.args(["--unshare-user", "--uid", "1000", "--gid", "1000", "--unshare-pid", "--unshare-ipc"]);
    command.args(["--unshare-uts", "--hostname", "tally", "--new-session"]);
    command.arg("--ro-bind").arg(root).arg("/");
    command.args(["--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run"]);
    command.args(["--ro-bind-try", "/etc/resolv.conf", "/etc/resolv.conf"]);
    for (from, to) in [("machine-id", "/etc/machine-id"), ("hosts", "/etc/hosts"), ("app", "/app")] {
        command.arg("--ro-bind-try").arg(dir.join(from)).arg(to);
    }
    command.arg("--bind-try").arg(dir.join("home")).arg("/home/tally");
    if let Some(s) = settings {
        for (from, to) in [(&s.data_dir, "/data"), (&s.exports_dir, "/exports"), (&s.installer_dir, "/installer")] {
            command.args(["--bind", from, to]);
        }
    }
    command.args(["--chdir", "/", "--clearenv", "--setenv", "PATH", "/usr/local/bin:/usr/bin:/bin", "--"]);
    command
}

/// The `anywhere` command inside the server.
pub fn anywhere(app: &AppHandle, settings: Option<&Settings>) -> Answer<Command> {
    let dir = disk_dir(app)?;
    fs::create_dir_all(dir.join("home")).map_err(text)?;
    write_identity(&dir)?;
    let mut command = sandbox(&dir, &dir.join("root"), settings);
    command.arg("/usr/local/bin/anywhere");
    Ok(command)
}

/// The server's own code comes with the app, so updating the app never touches Tally or Wine.
pub fn push_code(app: &AppHandle) -> Answer<()> {
    static DONE: Mutex<bool> = Mutex::new(false);
    let mut done = DONE.lock().unwrap();
    if !*done {
        let code = disk_dir(app)?.join("app");
        clear(&code)?;
        fs::create_dir_all(&code).map_err(text)?;
        let out = program("tar")
            .args(["-x", "--no-same-owner", "-C"])
            .arg(&code)
            .stdin(File::open(bundled(app, "server.tar")?).map_err(text)?)
            .output()
            .map_err(|e| format!("tar: {e}"))?;
        if !out.status.success() {
            return Err(format!("The server's code could not be unpacked: {}", decode(&out.stderr)));
        }
        *done = true;
    }
    Ok(())
}

/// Ending the sandbox's first process ends everything in it. Ending only bwrap would leave the rest running.
pub fn kill(child: &mut Child) {
    let id = child.id();
    let inside = fs::read_to_string(format!("/proc/{id}/task/{id}/children")).unwrap_or_default();
    let _ = program("kill").arg("-9").args(inside.split_whitespace()).stderr(Stdio::null()).status();
    let _ = child.kill();
}

pub fn terminate(server: &mut Child) {
    kill(server);
}

// ---- One-time setup ----

fn clear(dir: &Path) -> Answer<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(())
}

/// `install` puts the new system in place of the old one by itself.
pub fn remove() -> Answer<()> {
    Ok(())
}

pub fn explain(error: String) -> String {
    if error.contains("bwrap: No such file") {
        return "Install the package \"bubblewrap\" with this Linux's software manager, then try again. The server runs in it."
            .into();
    }
    if error.contains("bwrap:") && ["ermission denied", "not permitted"].iter().any(|said| error.contains(said)) {
        return format!(
            "This Linux doesn't let the app open its sandbox. On Ubuntu and Linux Mint, use the .deb package \
             instead of the AppImage: it adds that permission.\n\n{error}"
        );
    }
    error
}

pub fn need_bytes(app: &AppHandle) -> u64 {
    system_bytes(app) + TALLY_BYTES
}

fn unpack_system(app: &AppHandle, new: &PathBuf) -> Answer<()> {
    fs::create_dir_all(new).map_err(text)?;
    let mut tar = program("tar")
        .args(["-x", "--no-same-owner", "-C"])
        .arg(new)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("tar: {e}"))?;
    let mut to = BufWriter::with_capacity(1 << 20, tar.stdin.take().ok_or("tar can't be reached")?);
    let sent = unpack(&bundled(app, "system.tar.xz")?, &mut to, unpacking(app, system_bytes(app), 1.0));
    drop(to); // tar finishes when its input ends
    let out = tar.wait_with_output().map_err(text)?;
    if !out.status.success() {
        return Err(format!("The server files could not be unpacked: {}", decode(&out.stderr)));
    }
    sent.map_err(|e| format!("The server files could not be unpacked: {e}"))
}

/// Always "ok": nothing here needs a restart.
pub fn install(app: &AppHandle, _settings: Settings, _asked: bool) -> Answer<String> {
    step(app, "Installing the server. This takes a minute or two…");
    let dir = disk_dir(app)?;
    let (root, new) = (dir.join("root"), dir.join("root.new"));
    clear(&new)?;
    let result = unpack_system(app, &new).and_then(|()| {
        // Find out now, not later, whether this Linux allows the sandbox.
        let out = sandbox(&dir, &new, None).arg("true").output().map_err(|e| explain(format!("bwrap: {e}")))?;
        if out.status.success() { Ok(()) } else { Err(explain(decode(&out.stderr))) }
    });
    if let Err(error) = result {
        let _ = clear(&new);
        return Err(error);
    }
    clear(&root)?;
    fs::rename(&new, &root).map_err(text)?;
    let _ = app.autolaunch().enable();
    Ok("ok".into())
}

/// Only Windows ever asks for it.
#[tauri::command]
pub fn restart_windows() -> Answer<()> {
    Err("Not needed on Linux.".into())
}
