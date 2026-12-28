# Development

## What is where

| Folder | Contents |
| --- | --- |
| `anywhere/` | The server: a Python package and command, both called `anywhere`. `server.py` web and sign-in, `sessions.py` Wine and virtual screens, `users.py` passwords and codes, `appliance.py` what the desktop app calls, `web/` the browser pages. |
| `desktop/` | The desktop app (Tauri): `src-tauri/src/main.rs`, with `windows.rs` (WSL) and `linux.rs` (sandbox) for what differs, `lock.rs` for the admin lock, and the pages in `ui/`. `src-tauri/linux/` has the `.deb` scripts and the AppArmor profile. |
| `wsl/` | Builds the small Linux system that both desktop apps install. |
| `Dockerfile`, `compose*.yml`, `docker/` | The Docker version. |
| `tests/` | Unit tests, a browser test with a stand-in for Tally (`e2e`), and the file-lock experiment (`wine_locking`). |

Windows and Linux run the same server and the same Wine version. How it fits together: [how-it-works.md](how-it-works.md).

## Checks

See [CONTRIBUTING.md](CONTRIBUTING.md).

## Release

1. Raise the version in `anywhere/__init__.py`, `desktop/src-tauri/Cargo.toml`, `Cargo.lock` and `tauri.conf.json`. All must match.
2. `scripts/package.sh` builds `booksanywhere_<version>_x64-setup.exe`, `booksanywhere_<version>_amd64.deb` and `booksanywhere_<version>_amd64.AppImage` in `dist/<version>/`, in Docker. It asks for the sudo password and needs the `ecombites-oms-dev` image, or another one with Rust, Tauri, cargo-xwin and NSIS named in `BUILD_IMAGE`. Only the two newest builds are kept.
3. Install them on a Windows PC and a Linux PC and try them with the real Tally.
4. `scripts/github-release.sh <version>` publishes it on GitHub.

## Rules learned the hard way

- **One Wine prefix for everybody.** With separate prefixes two people can open the same company "exclusively" and damage it.
- **Wine 11.0 from WineHQ, pinned** in both `Dockerfile` and `wsl/build-root.sh`. TallyPrime 7.2.1 crashes in Ubuntu's Wine 9.0. Try a newer Wine with the real Tally first.
- **Tally's installer needs a folder it can write to,** and it hangs inside a named Wine desktop. So a read-only installer folder is copied first, and the installer runs without that desktop.
- **`cloudflared` quick tunnels run with `--config /dev/null`.** Otherwise a config file on the computer overrides `--url`, and every page is a 404.
- **A new tunnel address is shown 15 seconds after it connects.** Looking it up earlier makes the "not found" answer stick for a minute.
- **Through a `trycloudflare.com` address only users with an authenticator code may sign in.**
- **The Windows download is kept small** by `wsl/trim.sh` (removes unused packages by force, so `apt` is broken in there afterwards) and by xz. The app turns the `.tar.xz` back into a plain `.tar` for WSL, because older versions of WSL can't read xz. After changing the list, try installing Tally, opening a company, and exporting to PDF and Excel.
- **Texts for one system only** are marked with `data-on="windows"` or `data-on="linux"` in `ui/index.html`.
- **Hiding a button protects nothing.** In the desktop app every command that changes or reveals something starts with `guard()` in `main.rs`; the rules for the lock are in `lock.rs`. Do the same in new commands. A forgotten first line is a hole.
- **On Linux, never start the sandbox with `--die-with-parent`.** It means the thread that started it, and Tauri's threads come and go. The server ends when its standard input closes.
- **On Linux, start other programs with `program()`** in `linux.rs`. It keeps the libraries of the AppImage away from them.
- **Printing on Linux goes through `localhost:631`.** Wine finds the CUPS printers there by itself. Don't connect `/run/cups/cups.sock` to the sandbox: CUPS would see the owner's account behind it, which may be allowed to manage printers.
- **Tally's folders are set once,** by `anywhere/tally_ini.py`, the first time an installed Tally is opened. It never changes a path that someone chose, or hides companies that are already on C:.
- **On Linux the system and Tally are in separate folders** (`root` and `home` in `~/.local/share/BooksAnywhere-server`), so replacing the system keeps Tally. On Windows it doesn't.
- **An app update keeps the old Linux system.** Only a first setup, or a raised `SYSTEM` number, installs the new one.
- **Never look for `tally.exe` on E:.** Everyone who signs in can upload there, and could so run any program.
- **Full screen means the whole page,** not only the Tally area. On PCs with a touchscreen noVNC draws the mouse pointer outside that area, and it vanishes.
- **The web pages must link to the source code.** The AGPL asks for that.
- The stand-in in `tests/e2e` doesn't behave like Tally in everything. Test changes to installing or starting with the real one.
