"""Runs the gateway inside the small Linux system that the desktop apps install.

`anywhere serve` reads one line of JSON settings from standard input, connects the chosen
folders and starts the gateway. It stops when standard input closes, so nothing keeps
running if the app goes away. Every other command goes to the normal command line, as
the "tally" user.

On Windows this starts as root in WSL. On Linux it already is "tally", in a sandbox where
the app has connected the folders and set the machine's identity (desktop/src-tauri/src/linux.rs).
"""

from __future__ import annotations

import json
import os
import signal
import subprocess
import sys
import threading
import uuid
from pathlib import Path

USER = "tally"
HOME = "/home/tally"
FOLDERS = {"data_dir": "/data", "exports_dir": "/exports", "installer_dir": "/installer"}


def environment(settings: dict) -> dict[str, str]:
    """A clean environment: nothing leaks in from Windows."""
    return {
        "PATH": "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        "HOME": HOME,
        "USER": USER,
        "LANG": "C.UTF-8",
        "TZ": str(settings.get("timezone") or "Asia/Kolkata"),
        "PYTHONPATH": "/app",
        "PYTHONUNBUFFERED": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
        "WINEDLLOVERRIDES": "mscoree,mshtml=",
        # WSL passes this on to "localhost" in Windows. Other computers can't reach it.
        "ANYWHERE_HOST": "127.0.0.1",
        "ANYWHERE_PORT": str(int(settings.get("port") or 8080)),
        "ANYWHERE_STATE": f"{HOME}/state",
        "WINEPREFIX": f"{HOME}/wine",
        "ANYWHERE_DATA": "/data",
        "ANYWHERE_EXPORTS": "/exports",
        "ANYWHERE_INSTALLER": "/installer",
        "MAX_SESSIONS": str(int(settings.get("max_sessions") or 1)),
    }


def is_root() -> bool:
    return os.geteuid() == 0


def as_user(*command: str) -> list[str]:
    if not is_root():
        return list(command)
    return ["setpriv", "--reuid", USER, "--regid", USER, "--init-groups", "--no-new-privs", *command]


def identity(path: Path = Path("/etc/machine-id")) -> None:
    """Tally's licence belongs to one machine, so make an identity once and then keep it."""
    if not path.exists() or not path.read_text().strip():
        path.write_text(uuid.uuid4().hex + "\n")


def mount(settings: dict) -> None:
    for key, target in FOLDERS.items():
        folder = settings.get(key)
        if not folder:
            continue
        subprocess.run(["umount", target], stderr=subprocess.DEVNULL, check=False)
        done = subprocess.run(
            ["mount", "-t", "drvfs", folder, target, "-o", "uid=1000,gid=1000,umask=0077"],
            capture_output=True, text=True, check=False,
        )  # fmt: skip
        if done.returncode:
            sys.exit(f"Could not open the folder {folder}: {done.stderr.strip()}")


def screens(folder: Path = Path("/tmp/.X11-unix")) -> None:
    """Make the folder where virtual screens put their sockets.

    WSL mounts its own read-only one there, for Linux windows on the Windows desktop.
    Cover it with ours, which also keeps Tally sessions away from that desktop.
    """
    folder.mkdir(exist_ok=True)
    try:
        folder.chmod(0o1777)
    except OSError:
        subprocess.run(["mount", "-t", "tmpfs", "-o", "mode=1777", "tmpfs", str(folder)], check=True)


def serve() -> int:
    settings = json.loads(sys.stdin.readline())
    if is_root():
        identity()
        mount(settings)
    env = environment(settings)
    screens()
    devnull = subprocess.DEVNULL
    server = subprocess.Popen(as_user("python3", "-m", "anywhere", "serve"), env=env, stdin=devnull, cwd=HOME)
    tunnel = None
    if settings.get("tunnel_token"):
        tunnel = subprocess.Popen(
            as_user("cloudflared", "tunnel", "--no-autoupdate", "run"),
            env={**env, "TUNNEL_TOKEN": settings["tunnel_token"]}, stdin=devnull, cwd=HOME,
        )  # fmt: skip

    def wait_for_close() -> None:
        while sys.stdin.readline():
            pass
        server.send_signal(signal.SIGTERM)

    threading.Thread(target=wait_for_close, daemon=True).start()
    code = server.wait()
    if tunnel:
        tunnel.terminate()
        tunnel.wait()
    if not is_root():
        # Everything in the sandbox ends with this program, so let Wine save its registry first.
        for option in ("-k", "-w"):
            try:
                subprocess.run(["wineserver", option], env=env, stderr=devnull, timeout=8, check=False)
            except subprocess.TimeoutExpired:
                break
    return max(code, 0)


def tunnel(port: int) -> int:
    """A public https://....trycloudflare.com address, new each time. Stops when standard input closes."""
    cloudflared = subprocess.Popen(
        # Rules in a configuration file would replace --url, so read an empty one.
        as_user("cloudflared", "tunnel", "--config", "/dev/null", "--no-autoupdate", "--url", f"http://127.0.0.1:{port}"),
        env=environment({}), stdin=subprocess.DEVNULL, stderr=subprocess.STDOUT, cwd=HOME,
    )  # fmt: skip

    def wait_for_close() -> None:
        while sys.stdin.readline():
            pass
        cloudflared.terminate()

    threading.Thread(target=wait_for_close, daemon=True).start()
    return max(cloudflared.wait(), 0)


def main() -> None:
    if sys.argv[1:] == ["serve"]:
        sys.exit(serve())
    if sys.argv[1:2] == ["tunnel"]:
        sys.exit(tunnel(int(sys.argv[2])))
    command = as_user("python3", "-m", "anywhere", *sys.argv[1:])
    os.execvpe(command[0], command, environment({}))


if __name__ == "__main__":
    main()
