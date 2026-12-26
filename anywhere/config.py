"""Settings, all read from environment variables (see .env.example)."""

from __future__ import annotations

import os
from dataclasses import dataclass, field
from pathlib import Path


def _path(name: str, default: str) -> Path:
    return Path(os.environ.get(name) or default).expanduser()


@dataclass
class Config:
    host: str = field(default_factory=lambda: os.environ.get("ANYWHERE_HOST") or "127.0.0.1")
    port: int = field(default_factory=lambda: int(os.environ.get("ANYWHERE_PORT") or 8080))
    # users.json and the per-session sockets live here. Never share this folder.
    state_dir: Path = field(default_factory=lambda: _path("ANYWHERE_STATE", "~/.local/share/anywhere-for-tally"))
    # One Wine prefix shared by everyone. See docs/how-it-works.md before changing this.
    prefix: Path = field(default_factory=lambda: _path("WINEPREFIX", "~/.wine"))
    # Drive letters shown inside Tally: T: = data, E: = exports, I: = installer.
    data_dir: Path = field(default_factory=lambda: _path("ANYWHERE_DATA", "./data"))
    exports_dir: Path = field(default_factory=lambda: _path("ANYWHERE_EXPORTS", "./exports"))
    installer_dir: Path = field(default_factory=lambda: _path("ANYWHERE_INSTALLER", "./installer"))
    novnc_dir: Path = field(default_factory=lambda: _path("NOVNC_DIR", "/usr/share/novnc"))
    # Leave empty to search the Wine C: drive for tally.exe.
    tally_exe: str = field(default_factory=lambda: os.environ.get("TALLY_EXE", ""))
    max_sessions: int = field(default_factory=lambda: int(os.environ.get("MAX_SESSIONS") or 1))
    login_hours: int = field(default_factory=lambda: int(os.environ.get("LOGIN_HOURS") or 12))
    max_upload_mb: int = field(default_factory=lambda: int(os.environ.get("MAX_UPLOAD_MB") or 90))
