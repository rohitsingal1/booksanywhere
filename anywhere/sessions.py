"""Starts Tally for each user on a private virtual screen.

Every session runs in the SAME Wine prefix, on its own X display and its own Windows
desktop. That is deliberate. Windows programs protect shared files with "share modes",
and Wine only enforces those between programs that share a prefix. With one prefix per
user, two people could both get "exclusive" access to the same company file.
tests/wine_locking demonstrates this.
"""

from __future__ import annotations

import asyncio
import logging
import os
import secrets
import shutil
import signal
import time
from dataclasses import dataclass, field
from pathlib import Path

from anywhere import tally_ini
from anywhere.config import Config

log = logging.getLogger("anywhere")
MARK = "ANYWHERE_SESSION"
QUICK = 15  # seconds; Tally ending sooner than this has probably crashed
OPENBOX = Path(__file__).parent / "openbox.xml"


class SessionError(Exception):
    """A problem the user should read."""


@dataclass
class Session:
    user: str
    width: int
    height: int
    installing: bool = False
    id: str = field(default_factory=lambda: secrets.token_hex(8))
    started: float = field(default_factory=time.time)
    viewers: int = 0
    socket: Path = Path()
    xvnc: asyncio.subprocess.Process | None = None
    windows: asyncio.subprocess.Process | None = None
    app: asyncio.subprocess.Process | None = None
    watcher: asyncio.Task | None = None


class Sessions:
    def __init__(self, config: Config):
        self.config = config
        self.active: dict[str, Session] = {}
        self.ready = asyncio.Event()
        self.failed = ""
        self.notes: dict[str, str] = {}  # what to tell a user whose Tally ended at once
        self._lock = asyncio.Lock()
        self.run_dir = config.state_dir / "run"
        self.setup_copy = config.prefix / "drive_c" / "anywhere-setup"

    # ---- Wine set-up ----

    async def prepare(self) -> None:
        """Create the Wine prefix on first start and map the drive letters."""
        try:
            self.run_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
            os.chmod(self.run_dir, 0o700)
            for leftover in self.run_dir.iterdir():
                leftover.unlink()
            prefix = self.config.prefix
            if not (prefix / "system.reg").exists():
                log.info("Preparing Wine for the first time. This can take a minute.")
                prefix.mkdir(parents=True, exist_ok=True)
                await self._wine("wineboot", "-i")
                # Without this, Z: would show the whole file system in Tally's folder pickers.
                (prefix / "dosdevices" / "z:").unlink(missing_ok=True)
            self._map_drives()
            self.ready.set()
            log.info("Ready.")
        except Exception as error:
            self.failed = f"Wine could not start: {error}"
            log.exception("Wine set-up failed")

    async def _wine(self, *command: str) -> None:
        env = {**os.environ, "WINEPREFIX": str(self.config.prefix), "WINEDEBUG": "-all"}
        env.pop("DISPLAY", None)
        process = await asyncio.create_subprocess_exec(
            *command, env=env, stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL
        )
        code = await process.wait()
        if code:
            raise RuntimeError(f"{command[0]} stopped with code {code}")
        wait = await asyncio.create_subprocess_exec("wineserver", "-w", env=env)
        await wait.wait()

    def _map_drives(self) -> None:
        drives = self.config.prefix / "dosdevices"
        drives.mkdir(parents=True, exist_ok=True)
        for letter, folder in (
            ("t:", self.config.data_dir),
            ("e:", self.config.exports_dir),
            ("i:", self.config.installer_dir),
        ):
            folder.mkdir(parents=True, exist_ok=True)
            link, target = drives / letter, folder.resolve()
            if link.is_symlink() and link.resolve() == target:
                continue
            if link.is_symlink() or link.exists():
                log.warning("Drive %s already points at %s, leaving it alone", letter.upper(), link.resolve())
                continue
            link.symlink_to(target)

    # ---- Finding programs ----

    def find_versions(self) -> list[str]:
        """Windows path of every installed tally.exe, the most recently installed first.

        Its folder can have any name. Never look on E:, because everyone who signs in can
        put files there. T: may belong to a Tally on another computer, so it comes last."""
        if self.config.tally_exe:
            return [self.config.tally_exe]
        return _programs("C", self.config.prefix / "drive_c") or _programs("T", self.config.data_dir, deepest=3)

    def find_installer(self) -> str | None:
        folder = self.config.installer_dir
        programs = [path for path in folder.glob("*") if path.suffix.lower() == ".exe"] if folder.is_dir() else []
        if not programs:
            return None
        return "I:\\" + max(programs, key=lambda path: path.stat().st_mtime).name

    def _connect_folders(self, program: str, versions: int) -> None:
        """Tally works without this too, so a problem here must not stop it from opening."""
        drives = self.config.prefix / "dosdevices"
        try:
            tally_ini.connect(
                program,
                self.config.prefix / "drive_c",
                # Another version must not open, and perhaps convert, the companies of the first by itself.
                data=versions == 1 and (drives / "t:").resolve() == self.config.data_dir.resolve(),
                exports=(drives / "e:").resolve() == self.config.exports_dir.resolve(),
            )
        except OSError:
            log.exception("Tally's folders could not be set")

    def _runnable(self, installer: str) -> str:
        """Tally's installer refuses to start from a folder it can't write to, such as the
        read-only one in compose.yml. Then run a copy on C:, removed when it closes."""
        if os.access(self.config.installer_dir, os.W_OK):
            return installer
        name = installer.removeprefix("I:\\")
        self.setup_copy.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(self.config.installer_dir / name, self.setup_copy / name)
        return f"C:\\{self.setup_copy.name}\\{name}"

    # ---- Sessions ----

    async def start(
        self, user: str, width: int, height: int, *, installing: bool = False, version: str = ""
    ) -> Session:
        async with self._lock:
            if self.failed:
                raise SessionError(self.failed)
            if not self.ready.is_set():
                raise SessionError("Wine is still being prepared. Try again in a minute.")
            if user in self.active:
                return self.active[user]
            if len(self.active) >= self.config.max_sessions:
                raise SessionError(
                    f"All {self.config.max_sessions} allowed session(s) are in use. "
                    "Someone has to quit Tally first."
                )
            if self.active and (installing or any(s.installing for s in self.active.values())):
                raise SessionError("Tally can only be installed or updated while nobody else is using it.")
            versions = [] if installing else self.find_versions()
            if version and version not in versions:
                raise SessionError("That Tally version is not installed any more.")
            program = self.find_installer() if installing else version or next(iter(versions), None)
            if not program:
                raise SessionError(
                    "No installer found. Put Tally's setup .exe in the installer folder."
                    if installing
                    else "Tally is not installed yet. An admin can install it from this page."
                )
            self.notes.pop(user, None)
            session = Session(user, width, height, installing)
            try:
                if installing:
                    program = await asyncio.to_thread(self._runnable, program)
                elif not self.active and program[:2].upper() == "C:":  # Tally reads them only at its start
                    await asyncio.to_thread(self._connect_folders, program, len(versions))
                await self._launch(session, program)
            except BaseException:
                await self._clean_up(session)
                raise
            self.active[user] = session
            session.watcher = asyncio.create_task(self._watch(session))
            log.info("Session for %s started (%s)", user, program)
            return session

    async def _launch(self, session: Session, program: str) -> None:
        session.socket = self.run_dir / f"{session.id}.sock"
        auth = self.run_dir / f"{session.id}.auth"
        env = {**os.environ, MARK: session.id}
        env.pop("WAYLAND_DISPLAY", None)

        # An X screen that only we can reach: no TCP port, and a cookie file for X programs.
        cookie = secrets.token_hex(16)
        auth.touch(mode=0o600)
        await self._run("xauth", "-q", "-f", str(auth), "add", ":0", ".", cookie, env=env)
        read, write = os.pipe()
        try:
            session.xvnc = await asyncio.create_subprocess_exec(
                "Xvnc", "-displayfd", str(write), "-auth", str(auth), "-noreset",
                "-nolisten", "tcp",
                "-geometry", f"{session.width}x{session.height}", "-depth", "24",
                "-SecurityTypes", "None", "-rfbport", "-1",
                "-rfbunixpath", str(session.socket), "-rfbunixmode", "0600",
                "-AcceptSetDesktopSize=0", "-AlwaysShared", "-desktop", "Tally",
                env=env, pass_fds=(write,),
                stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL,
            )  # fmt: skip
            os.close(write)
            write = -1
            number = await asyncio.wait_for(asyncio.to_thread(_line, read), 15)
        except TimeoutError:
            raise SessionError("The virtual screen did not start.") from None
        finally:
            os.close(read)
            if write != -1:
                os.close(write)
        if not number.strip():
            raise SessionError("The virtual screen did not start.")
        display = f":{int(number)}"
        await self._run("xauth", "-q", "-f", str(auth), "add", display, ".", cookie, env=env)

        env |= {
            "DISPLAY": display,
            "XAUTHORITY": str(auth),
            "WINEPREFIX": str(self.config.prefix),
            # Real errors go to the server's log; Wine's many "fixme" notes don't.
            "WINEDEBUG": os.environ.get("WINEDEBUG", "fixme-all"),
        }
        session.windows = await asyncio.create_subprocess_exec(
            "openbox", "--sm-disable", "--config-file", str(OPENBOX), env=env,
            stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL,
        )  # fmt: skip
        # A named Windows desktop keeps this session's windows apart from everyone else's.
        # Not for the installer: Tally's hangs there with Wine 11, and it always runs alone.
        desktop = ["explorer", f"/desktop=anywhere-{session.id},{session.width}x{session.height}"]
        session.app = await asyncio.create_subprocess_exec(
            "wine", *([] if session.installing else desktop), program,
            env=env, stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.DEVNULL,
        )  # fmt: skip

    async def _run(self, *command: str, env: dict[str, str]) -> None:
        process = await asyncio.create_subprocess_exec(
            *command, env=env, stdout=asyncio.subprocess.DEVNULL, stderr=asyncio.subprocess.DEVNULL
        )
        if await process.wait():
            raise SessionError(f"{command[0]} failed to run.")

    async def _watch(self, session: Session) -> None:
        """When Tally is closed from inside, or the screen dies, tidy up."""
        assert session.app and session.xvnc
        await asyncio.wait(
            [asyncio.create_task(session.app.wait()), asyncio.create_task(session.xvnc.wait())],
            return_when=asyncio.FIRST_COMPLETED,
        )
        ended = "Tally was closed" if session.app.returncode is not None else "the virtual screen stopped"
        log.info("Session for %s ended: %s (exit codes: app %s, screen %s)",
                 session.user, ended, session.app.returncode, session.xvnc.returncode)  # fmt: skip
        lasted = time.time() - session.started
        if session.installing:
            self.notes[session.user] = "The installer has closed. If it finished, press Open Tally."
        elif lasted < QUICK:
            self.notes[session.user] = (
                f"Tally closed by itself after {lasted:.0f} seconds. The server's log may say why."
            )
        await self._clean_up(session)

    async def stop(self, user: str) -> bool:
        """Force a session closed. Tally gets no chance to save an open voucher."""
        session = self.active.get(user)
        if not session:
            return False
        if session.watcher:
            session.watcher.cancel()
        await self._clean_up(session)
        log.info("Session for %s was closed by request", user)
        return True

    async def stop_all(self) -> None:
        for user in list(self.active):
            await self.stop(user)

    async def _clean_up(self, session: Session) -> None:
        for number in (signal.SIGTERM, signal.SIGKILL):
            pids = _marked(session.id)
            for pid in pids:
                try:
                    os.kill(pid, number)
                except ProcessLookupError:
                    pass
            for _ in range(20):
                if not _marked(session.id):
                    break
                await asyncio.sleep(0.1)
            else:
                continue
            break
        for process in (session.app, session.windows, session.xvnc):
            if process and process.returncode is None:
                await process.wait()
        for path in self.run_dir.glob(f"{session.id}.*"):
            path.unlink(missing_ok=True)
        if session.installing:
            shutil.rmtree(self.setup_copy, ignore_errors=True)
        if self.active.get(session.user) is session:
            del self.active[session.user]


def _programs(letter: str, root: Path, deepest: int | None = None) -> list[str]:
    """Every tally.exe on a drive. `deepest` limits the search where there is a lot of company data."""
    found: list[Path] = []
    for folder, names, files in os.walk(root):
        depth = len(Path(folder).relative_to(root).parts)
        # Windows' own programs, and unpacked installers in people's temporary folders.
        skip = {"windows"} if not depth else {"appdata"}
        names[:] = [] if depth == deepest else [name for name in names if name.lower() not in skip]
        found += [Path(folder, name) for name in files if name.lower() == "tally.exe"]
    found.sort(key=lambda path: path.stat().st_mtime, reverse=True)
    return [f"{letter}:\\" + str(path.relative_to(root)).replace("/", "\\") for path in found]


def _line(fd: int) -> bytes:
    """Xvnc writes its number and the newline separately, and dies if we hang up in between."""
    text = b""
    while not text.endswith(b"\n") and (part := os.read(fd, 16)):
        text += part
    return text


def _marked(session_id: str) -> list[int]:
    """Programs belonging to a session. Wine detaches its children, so a process
    group is not enough; the environment variable follows them everywhere."""
    wanted = f"{MARK}={session_id}".encode()
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if wanted not in (entry / "environ").read_bytes().split(b"\0"):
                continue
            # Shared by every session: stopping one would take the other users down too.
            # (Linux cuts names to 15 letters: the last two are Tally's scheduler and gateway services.)
            if (
                (entry / "comm")
                .read_text()
                .strip()
                .startswith(
                    (
                        "wineserver",
                        "services.exe",
                        "winedevice.exe",
                        "plugplay.exe",
                        "svchost.exe",
                        "rpcss.exe",
                        "tallyscheduler",
                        "tallygateway",
                    )  # fmt: skip
                )
            ):
                continue
            if (entry / "stat").read_text().rsplit(")", 1)[1].split()[0] == "Z":
                continue
            found.append(int(entry.name))
        except (OSError, IndexError):
            continue
    return found
