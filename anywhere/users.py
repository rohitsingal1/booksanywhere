"""User accounts: scrypt password hashes and optional authenticator-app codes."""

from __future__ import annotations

import base64
import hashlib
import hmac
import json
import os
import re
import secrets
import struct
import time
from pathlib import Path

NAME = re.compile(r"[a-z0-9][a-z0-9_-]{0,30}")
MIN_PASSWORD = 10


def _hash(password: str, salt: bytes) -> bytes:
    return hashlib.scrypt(password.encode(), salt=salt, n=2**15, r=8, p=1, maxmem=64 * 1024 * 1024)


def totp(secret: str, counter: int) -> str:
    """RFC 6238 code (SHA-1, 6 digits), which every authenticator app supports."""
    digest = hmac.new(base64.b32decode(secret), struct.pack(">Q", counter), hashlib.sha1).digest()
    offset = digest[-1] & 15
    number = struct.unpack(">I", digest[offset : offset + 4])[0] & 0x7FFFFFFF
    return f"{number % 1_000_000:06d}"


def new_secret() -> str:
    return base64.b32encode(secrets.token_bytes(20)).decode()


def matching(secret: str, code: str) -> int | None:
    """The time step a code belongs to, allowing for clocks that are half a minute off."""
    now = int(time.time()) // 30
    for counter in (now - 1, now, now + 1):
        if hmac.compare_digest(totp(secret, counter).encode(), code.strip().encode()):
            return counter
    return None


class Users:
    def __init__(self, path: Path):
        self.path = path
        self._used_codes: dict[str, int] = {}

    def load(self) -> dict[str, dict]:
        try:
            return json.loads(self.path.read_text())
        except FileNotFoundError:
            return {}

    def _save(self, users: dict[str, dict]) -> None:
        self.path.parent.mkdir(parents=True, exist_ok=True)
        temporary = self.path.with_suffix(".tmp")
        fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        with os.fdopen(fd, "w") as handle:
            json.dump(users, handle, indent=2)
        temporary.replace(self.path)

    def set(self, name: str, password: str, *, admin: bool = False, two_factor: bool = False) -> str | None:
        """Create or replace a user. Returns the authenticator secret, if one was made."""
        if not NAME.fullmatch(name):
            raise ValueError("User names may use a-z, 0-9, - and _ only (31 characters at most).")
        if len(password) < MIN_PASSWORD:
            raise ValueError(f"Use a password of at least {MIN_PASSWORD} characters.")
        salt = secrets.token_bytes(16)
        secret = new_secret() if two_factor else None
        users = self.load()
        users[name] = {
            "salt": salt.hex(),
            "hash": _hash(password, salt).hex(),
            "admin": admin,
            "totp": secret,
        }
        self._save(users)
        return secret

    def edit(
        self, name: str, *, password: str = "", admin: bool | None = None, two_factor: bool | None = None
    ) -> str | None:
        """Change only what is given. Returns the authenticator secret, if a new one was made."""
        users = self.load()
        if name not in users:
            raise ValueError(f"No user called {name}.")
        if admin is False and self.only_admin(name):
            raise ValueError("This is the only admin. Make someone else an admin first.")
        user, secret = users[name], None
        if password:
            if len(password) < MIN_PASSWORD:
                raise ValueError(f"Use a password of at least {MIN_PASSWORD} characters.")
            salt = secrets.token_bytes(16)
            user |= {"salt": salt.hex(), "hash": _hash(password, salt).hex()}
        if admin is not None:
            user["admin"] = admin
        if two_factor is False:
            user["totp"] = None
        elif two_factor and not user.get("totp"):
            secret = user["totp"] = new_secret()
        self._save(users)
        return secret

    def confirm(self, name: str, secret: str, code: str) -> bool:
        """Start asking for codes made with this secret, but only if the phone already makes the right ones."""
        users = self.load()
        if name not in users:
            raise ValueError(f"No user called {name}.")
        if matching(secret, code) is None:
            return False
        users[name]["totp"] = secret
        self._save(users)
        return True

    def only_admin(self, name: str) -> bool:
        return [other for other, data in self.load().items() if data["admin"]] == [name]

    def remove(self, name: str) -> bool:
        users = self.load()
        found = users.pop(name, None) is not None
        if found:
            self._save(users)
        return found

    def check(self, name: str, password: str, code: str = "") -> str:
        """Returns "ok", "bad", or "code" (password right, authenticator code missing or wrong)."""
        user = self.load().get(name)
        # Hash even for unknown names, so timing doesn't reveal who has an account.
        salt = bytes.fromhex(user["salt"]) if user else b"\0" * 16
        right = hmac.compare_digest(_hash(password, salt), bytes.fromhex(user["hash"]) if user else b"\0" * 64)
        if not user or not right:
            return "bad"
        if not user.get("totp"):
            return "ok"
        counter = matching(user["totp"], code)
        if counter is None or counter <= self._used_codes.get(name, 0):
            return "code"  # a code works once
        self._used_codes[name] = counter
        return "ok"
