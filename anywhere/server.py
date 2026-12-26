"""The web gateway: sign-in, the screen stream, and the exports folder."""

from __future__ import annotations

import asyncio
import json
import logging
import os
import re
import secrets
import time
from collections import defaultdict, deque
from pathlib import Path
from urllib.parse import quote, urlsplit

from aiohttp import WSMsgType, web

from anywhere import __version__
from anywhere.config import Config
from anywhere.sessions import SessionError, Sessions
from anywhere.users import Users

log = logging.getLogger("anywhere")
WEB = Path(__file__).parent / "web"
COOKIE = "anywhere"
# Cloudflare's account-free addresses have no Cloudflare Access in front, so a password alone isn't enough.
QUICK_TUNNEL = ".trycloudflare.com"
FAIL_WINDOW = 600
FAILS_PER_IP = 10
FAILS_PER_USER = 25


class Gateway:
    def __init__(self, config: Config):
        self.config = config
        self.users = Users(config.state_dir / "users.json")
        self.sessions = Sessions(config)
        # token -> (user, expiry, password hash at sign-in, so a password reset signs everyone out)
        self.logins: dict[str, tuple[str, float, str]] = {}
        self.fails: dict[str, deque[float]] = defaultdict(deque)
        self.sockets: dict[str, set[web.WebSocketResponse]] = defaultdict(set)

    def app(self) -> web.Application:
        app = web.Application(middlewares=[self.guard], client_max_size=self.config.max_upload_mb * 1024 * 1024)
        app.router.add_get("/", self.index)
        app.router.add_get("/healthz", self.health)
        app.router.add_post("/api/login", self.login)
        app.router.add_post("/api/logout", self.logout)
        app.router.add_get("/api/state", self.state)
        app.router.add_post("/api/session", self.start)
        app.router.add_delete("/api/session", self.stop)
        app.router.add_get("/api/screen", self.screen)
        app.router.add_get("/api/files", self.files)
        app.router.add_post("/api/files", self.upload)
        app.router.add_get("/api/files/{name}", self.download)
        app.router.add_delete("/api/files/{name}", self.delete)
        app.router.add_static("/static", WEB)
        for part in ("core", "vendor"):  # only the library, not noVNC's own pages
            if (self.config.novnc_dir / part).is_dir():
                app.router.add_static(f"/novnc/{part}", self.config.novnc_dir / part, follow_symlinks=True)
        app.cleanup_ctx.append(self._lifetime)
        return app

    async def _lifetime(self, _app: web.Application):
        prepare = asyncio.create_task(self.sessions.prepare())
        if not self.users.load():
            log.warning("No users yet. Add one with: anywhere user add NAME --admin")
        yield
        prepare.cancel()
        await self.sessions.stop_all()

    # ---- Security ----

    @web.middleware
    async def guard(self, request: web.Request, handler):
        # Another website must not be able to act through a signed-in browser.
        origin = request.headers.get("Origin")
        changes = request.method not in ("GET", "HEAD") or request.path == "/api/screen"
        if changes and (not origin or urlsplit(origin).netloc != request.host):
            raise web.HTTPForbidden(text="Wrong origin")
        if request.path.startswith("/api/") and request.path != "/api/login":
            token = request.cookies.get(COOKIE, "")
            user = self._signed_in(token)
            if not user:
                self.logins.pop(token, None)
                return web.json_response({"error": "Please sign in."}, status=401)
            request["user"], request["admin"], request["token"] = self.logins[token][0], bool(user["admin"]), token
        try:
            response = await handler(request)
        except SessionError as error:
            return web.json_response({"error": str(error)}, status=409)
        if not response.prepared:
            response.headers.update(
                {
                    "X-Frame-Options": "DENY",
                    "X-Content-Type-Options": "nosniff",
                    "Referrer-Policy": "no-referrer",
                    "Content-Security-Policy": "default-src 'self'; img-src 'self' data: blob:; "
                    "style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; "
                    "base-uri 'none'",
                }
            )
            response.headers.setdefault("Cache-Control", "no-cache")
        return response

    def _signed_in(self, token: str) -> dict | None:
        name, expires, password_hash = self.logins.get(token, ("", 0.0, ""))
        user = self.users.load().get(name)
        return user if user and expires > time.time() and user["hash"] == password_hash else None

    def _blocked(self, key: str, limit: int) -> bool:
        tries = self.fails[key]
        while tries and tries[0] < time.time() - FAIL_WINDOW:
            tries.popleft()
        if not tries:
            del self.fails[key]
            return False
        return len(tries) >= limit

    async def login(self, request: web.Request) -> web.Response:
        body = await _json(request)
        name = str(body.get("username", "")).strip().lower()[:40]
        # The gateway listens on this machine only, so cloudflared is what sets this header.
        ip = request.headers.get("CF-Connecting-IP") or request.remote or ""
        if self._blocked(f"ip:{ip}", FAILS_PER_IP) or self._blocked(f"user:{name}", FAILS_PER_USER):
            return web.json_response({"error": "Too many wrong tries. Wait ten minutes."}, status=429)
        result = await asyncio.to_thread(
            self.users.check, name, str(body.get("password", ""))[:200], str(body.get("code", ""))[:10]
        )
        if result != "ok":
            if result == "bad" or body.get("code"):
                self.fails[f"ip:{ip}"].append(time.time())
                self.fails[f"user:{name}"].append(time.time())
                log.warning("Failed sign-in for %r from %s", name, ip)
            if result == "code":
                text = (
                    "That code didn't work." if body.get("code") else "Enter the code from your authenticator app."
                )
                return web.json_response({"error": text, "code": True}, status=401)
            return web.json_response({"error": "Wrong user name or password."}, status=401)
        if request.host.endswith(QUICK_TUNNEL) and not self.users.load().get(name, {}).get("totp"):
            text = "From outside you also need an authenticator code. Ask your admin to turn it on for you."
            return web.json_response({"error": text}, status=403)
        now = time.time()
        self.logins = {token: value for token, value in self.logins.items() if value[1] > now}
        token = secrets.token_urlsafe(32)
        self.logins[token] = (
            name,
            now + self.config.login_hours * 3600,
            self.users.load().get(name, {}).get("hash", ""),
        )
        response = web.json_response({"ok": True})
        response.set_cookie(
            COOKIE, token, httponly=True, samesite="Strict", path="/",
            max_age=self.config.login_hours * 3600,
            secure=request.secure or request.headers.get("X-Forwarded-Proto") == "https",
        )  # fmt: skip
        log.info("%s signed in from %s", name, ip)
        return response

    async def logout(self, request: web.Request) -> web.Response:
        self.logins.pop(request["token"], None)
        for socket in list(self.sockets[request["token"]]):
            await socket.close()
        response = web.json_response({"ok": True})
        response.del_cookie(COOKIE, path="/")
        return response

    # ---- Pages and state ----

    async def index(self, _request: web.Request) -> web.StreamResponse:
        return web.FileResponse(WEB / "index.html")

    async def health(self, _request: web.Request) -> web.Response:
        if self.sessions.failed:
            return web.json_response({"ok": False}, status=503)
        return web.json_response({"ok": True, "version": __version__})

    async def state(self, request: web.Request) -> web.Response:
        sessions = self.sessions
        mine = sessions.active.get(request["user"])
        versions = await asyncio.to_thread(sessions.find_versions)
        state = {
            "user": request["user"],
            "admin": request["admin"],
            "ready": sessions.ready.is_set(),
            "problem": sessions.failed,
            "note": sessions.notes.get(request["user"], ""),
            "installed": bool(versions),
            "versions": versions,
            "installer": bool(sessions.find_installer()),
            "running": bool(mine),
            "used": len(sessions.active),
            "limit": self.config.max_sessions,
        }
        if request["admin"]:
            state["sessions"] = [
                {"user": s.user, "started": s.started, "viewers": s.viewers, "installing": s.installing}
                for s in sessions.active.values()
            ]
        return web.json_response(state)

    # ---- Tally sessions ----

    async def start(self, request: web.Request) -> web.Response:
        body = await _json(request)
        installing = body.get("install") is True
        if installing and not request["admin"]:
            raise web.HTTPForbidden(text="Only an admin can install Tally.")
        width = _clamp(body.get("width"), 1024, 2560)
        height = _clamp(body.get("height"), 640, 1600)
        version = str(body.get("version") or "")
        await self.sessions.start(request["user"], width, height, installing=installing, version=version)
        return web.json_response({"ok": True})

    async def stop(self, request: web.Request) -> web.Response:
        user = request.query.get("user", request["user"])
        if user != request["user"] and not request["admin"]:
            raise web.HTTPForbidden(text="Only an admin can close someone else's session.")
        return web.json_response({"ok": await self.sessions.stop(user)})

    async def screen(self, request: web.Request) -> web.WebSocketResponse:
        """Relay between the browser and the user's own virtual screen."""
        session = self.sessions.active.get(request["user"])
        if not session:
            raise web.HTTPNotFound(text="No session is running.")
        try:
            reader, writer = await asyncio.open_unix_connection(str(session.socket))
        except OSError:
            raise web.HTTPServiceUnavailable(text="The screen is not ready yet.") from None
        # The heartbeat keeps Cloudflare from dropping a quiet connection.
        socket = web.WebSocketResponse(protocols=("binary",), heartbeat=30, compress=False, max_msg_size=2**20)
        await socket.prepare(request)
        token = request["token"]
        self.sockets[token].add(socket)
        session.viewers += 1

        async def to_browser() -> None:
            while data := await reader.read(65536):
                await socket.send_bytes(data)
            await socket.close()

        async def expire() -> None:
            while self._signed_in(token):  # noqa: ASYNC110
                await asyncio.sleep(15)
            await socket.close()

        tasks = [asyncio.create_task(to_browser()), asyncio.create_task(expire())]
        try:
            async for message in socket:
                if message.type == WSMsgType.BINARY:
                    writer.write(message.data)
                    await writer.drain()
        except ConnectionError:
            pass
        finally:
            session.viewers -= 1
            self.sockets[token].discard(socket)
            if not self.sockets[token]:
                del self.sockets[token]
            for task in tasks:
                task.cancel()
            await asyncio.gather(*tasks, return_exceptions=True)
            writer.close()
        return socket

    # ---- Exports folder (drive E: in Tally) ----

    def _file(self, name: str) -> Path:
        if not name or name.startswith(".") or re.search(r'[/\\:\0<>"|?*]', name) or len(name.encode()) > 200:
            raise web.HTTPBadRequest(text="That file name can't be used.")
        path = self.config.exports_dir / name
        if path.is_symlink():
            raise web.HTTPNotFound()
        return path

    async def files(self, _request: web.Request) -> web.Response:
        found = []
        for path in self.config.exports_dir.iterdir():
            if path.is_file() and not path.is_symlink() and not path.name.startswith("."):
                info = path.stat()
                found.append({"name": path.name, "size": info.st_size, "modified": info.st_mtime})
        found.sort(key=lambda item: -item["modified"])
        return web.json_response(found)

    async def download(self, request: web.Request) -> web.StreamResponse:
        path = self._file(request.match_info["name"])
        if not path.is_file():
            raise web.HTTPNotFound(text="That file is gone.")
        return web.FileResponse(
            path, headers={"Content-Disposition": f"attachment; filename*=UTF-8''{quote(path.name)}"}
        )

    async def upload(self, request: web.Request) -> web.Response:
        if not request.content_type.startswith("multipart/"):
            raise web.HTTPBadRequest(text="Send a file.")
        limit = self.config.max_upload_mb * 1024 * 1024
        async for part in await request.multipart():
            if not getattr(part, "filename", None):
                continue
            path = self._file(part.filename)
            if path.exists():
                return web.json_response({"error": f"{path.name} is already there."}, status=409)
            temporary = path.with_name(f".upload-{secrets.token_hex(6)}")
            size = 0
            try:
                with open(temporary, "xb") as handle:
                    while chunk := await part.read_chunk(256 * 1024):
                        size += len(chunk)
                        if size > limit:
                            return web.json_response(
                                {"error": f"Files can be {self.config.max_upload_mb} MB at most."}, status=413
                            )
                        handle.write(chunk)
                os.replace(temporary, path)
            finally:
                temporary.unlink(missing_ok=True)
        return web.json_response({"ok": True})

    async def delete(self, request: web.Request) -> web.Response:
        path = self._file(request.match_info["name"])
        if path.is_file():
            path.unlink()
        return web.json_response({"ok": True})


async def _json(request: web.Request) -> dict:
    try:
        body = json.loads((await request.read())[:10_000])
    except ValueError:
        body = None
    if not isinstance(body, dict):
        raise web.HTTPBadRequest(text="Expected JSON.")
    return body


def _clamp(value: object, low: int, high: int) -> int:
    number = int(value) if isinstance(value, int | float) else low
    return max(low, min(high, number)) // 8 * 8


def run(config: Config) -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    config.state_dir.mkdir(parents=True, exist_ok=True, mode=0o700)
    web.run_app(Gateway(config).app(), host=config.host, port=config.port, access_log=None, print=None,
                shutdown_timeout=3)  # fmt: skip
