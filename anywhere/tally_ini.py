"""Points a newly installed Tally at drives T: (companies) and E: (exports), once.

Only Tally's own first settings are replaced. The untouched file is kept next to it as
tally.ini.original, which also marks the job as done: whatever people set later stays.
"""

from __future__ import annotations

import logging
import os
import re
import shutil
from pathlib import Path

log = logging.getLogger("anywhere")
KEPT = "tally.ini.original"


def connect(program: str, drive_c: Path, *, data: bool, exports: bool) -> None:
    """`program` is the Windows path of tally.exe. `data` and `exports` say which drives may be set."""
    home = _find(drive_c, program.rpartition("\\")[0])
    ini = home and _child(home, "tally.ini")
    if not home or not ini or (home / KEPT).exists():
        return
    old = ini.read_bytes()
    new = old
    if data and (now := _value(new, "Data")) and _on_c(now) and not _has_companies(_find(drive_c, now)):
        new = _set(new, "Data", "T:\\")
    if exports and (now := _value(new, "Export Path")) and _find(drive_c, now) == home:
        new = _set(new, "Export Path", "E:\\")
    shutil.copy2(ini, home / KEPT)
    if new != old:
        temporary = home / ".tally.ini.new"
        temporary.write_bytes(new)
        shutil.copymode(ini, temporary)
        os.replace(temporary, ini)
        log.info("Tally in %s now uses Data=%s and Export Path=%s", home.name, _value(new, "Data"),
                 _value(new, "Export Path"))  # fmt: skip


def _line(key: str) -> re.Pattern[bytes]:
    # Comments start with ;; and so never match.
    return re.compile(
        rb"^([ \t]*" + re.escape(key.encode()) + rb"[ \t]*=[ \t]*)([^\r\n]*?)([ \t]*)(?=\r?$)", re.M | re.I
    )


def _value(text: bytes, key: str) -> str:
    """Empty unless the setting is there exactly once: with several, a person has been at work."""
    found = _line(key).findall(text)
    return found[0][1].decode("utf-8", "replace") if len(found) == 1 else ""


def _set(text: bytes, key: str, value: str) -> bytes:
    return _line(key).sub(lambda match: match[1] + value.encode() + match[3], text)


def _on_c(path: str) -> bool:
    return path[:3].lower() == "c:\\"


def _child(folder: Path, name: str) -> Path | None:
    """Windows ignores upper and lower case, Linux doesn't."""
    return next((path for path in folder.iterdir() if path.name.lower() == name.lower()), None)


def _find(drive_c: Path, path: str) -> Path | None:
    if not _on_c(path):
        return None
    found: Path | None = drive_c
    for name in path[3:].split("\\"):
        if name:
            found = _child(found, name) if found and found.is_dir() else None
    return found


def _has_companies(folder: Path | None) -> bool:
    """Tally names a company's folder with a number, such as 10000."""
    return bool(folder and folder.is_dir() and any(path.name.isdigit() for path in folder.iterdir()))
