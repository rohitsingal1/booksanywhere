import asyncio
import io
import json
import os
import re
import time
from pathlib import Path

import pytest
from aiohttp import FormData, WSServerHandshakeError

from anywhere import appliance, cli
from anywhere.config import Config
from anywhere.server import FAILS_PER_IP, Gateway
from anywhere.sessions import Session, SessionError, Sessions
from anywhere.users import Users, totp

PASSWORD = "correct horse battery"


@pytest.fixture
def config(tmp_path):
    novnc = tmp_path / "novnc"
    (novnc / "core").mkdir(parents=True)
    for name in ("exports", "prefix/drive_c", "installer"):
        (tmp_path / name).mkdir(parents=True)
    return Config(
        state_dir=tmp_path / "state", prefix=tmp_path / "prefix", data_dir=tmp_path / "data",
        exports_dir=tmp_path / "exports", installer_dir=tmp_path / "installer", novnc_dir=novnc,
        tally_exe="", max_sessions=1, max_upload_mb=1,
    )  # fmt: skip


@pytest.fixture
async def site(config, aiohttp_client, monkeypatch):
    async def no_wine(self):
        self.ready.set()

    monkeypatch.setattr(Sessions, "prepare", no_wine)
    gateway = Gateway(config)
    gateway.users.set("rohit", PASSWORD, admin=True)
    gateway.users.set("asha", PASSWORD)
    client = await aiohttp_client(gateway.app())
    client.gateway = gateway
    client.here = {"Origin": f"http://{client.host}:{client.port}"}
    return client


async def sign_in(site, name="rohit", password=PASSWORD, **more):
    return await site.post("/api/login", json={"username": name, "password": password, **more}, headers=site.here)


def test_totp_matches_the_rfc():
    secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"
    assert totp(secret, 59 // 30) == "287082"
    assert totp(secret, 1111111109 // 30) == "081804"


def test_a_code_works_only_once(tmp_path):
    users = Users(tmp_path / "users.json")
    secret = users.set("rohit", PASSWORD, two_factor=True)
    assert users.check("rohit", PASSWORD) == "code"
    code = totp(secret, int(time.time()) // 30)
    assert users.check("rohit", PASSWORD, code) == "ok"
    assert users.check("rohit", PASSWORD, code) == "code"
    assert users.check("rohit", "wrong", code) == "bad"


def test_users_file_is_private_and_has_no_password(tmp_path):
    users = Users(tmp_path / "users.json")
    users.set("rohit", PASSWORD)
    assert users.path.stat().st_mode & 0o077 == 0
    assert PASSWORD not in users.path.read_text()
    with pytest.raises(ValueError):
        users.set("rohit", "short")
    with pytest.raises(ValueError):
        users.set("../x", PASSWORD)


def test_editing_changes_only_what_is_given(tmp_path):
    users = Users(tmp_path / "users.json")
    users.set("rohit", PASSWORD, admin=True)
    users.set("asha", PASSWORD)
    assert users.edit("asha", admin=True) is None
    assert users.check("asha", PASSWORD) == "ok" and users.load()["asha"]["admin"]
    users.edit("asha", password="another password")
    assert users.check("asha", PASSWORD) == "bad" and users.check("asha", "another password") == "ok"
    assert users.edit("asha", two_factor=True) and users.check("asha", "another password") == "code"
    assert users.edit("asha", two_factor=True) is None  # keeps the key that is already in the phone
    users.edit("asha", admin=False)
    with pytest.raises(ValueError, match="only admin"):
        users.edit("rohit", admin=False)


def test_the_last_admin_cannot_be_removed(tmp_path, monkeypatch, capsys):
    monkeypatch.setenv("ANYWHERE_STATE", str(tmp_path))
    users = Users(tmp_path / "users.json")
    users.set("rohit", PASSWORD, admin=True)
    users.set("asha", PASSWORD)

    def anywhere(*command):
        monkeypatch.setattr("sys.argv", ["anywhere", "user", *command])
        cli.main()

    with pytest.raises(SystemExit, match="only admin"):
        anywhere("remove", "rohit")
    anywhere("remove", "asha")
    capsys.readouterr()
    anywhere("list", "--json")
    assert json.loads(capsys.readouterr().out) == [{"name": "rohit", "admin": True, "two_factor": False}]


async def test_everything_needs_a_sign_in(site):
    for method, path in (("GET", "state"), ("GET", "files"), ("GET", "files/a"), ("GET", "screen"),
                         ("POST", "session"), ("DELETE", "session"), ("POST", "files")):  # fmt: skip
        response = await site.request(method, f"/api/{path}", headers=site.here)
        assert response.status == 401, path


async def test_sign_in_and_out(site):
    assert (await sign_in(site, password="nope")).status == 401
    response = await sign_in(site)
    assert response.status == 200
    cookie = response.headers["Set-Cookie"]
    assert "HttpOnly" in cookie and "SameSite=Strict" in cookie
    assert (await (await site.get("/api/state")).json())["admin"] is True
    await site.post("/api/logout", headers=site.here)
    assert (await site.get("/api/state")).status == 401


async def test_cookie_is_secure_behind_the_tunnel(site):
    site.here["X-Forwarded-Proto"] = "https"
    assert "Secure" in (await sign_in(site)).headers["Set-Cookie"]


async def test_guessing_is_blocked(site):
    for _ in range(FAILS_PER_IP):
        assert (await sign_in(site, password="nope")).status == 401
    assert (await sign_in(site)).status == 429


async def test_password_reset_or_removal_signs_people_out(site):
    await sign_in(site)
    site.gateway.users.set("rohit", "another password", admin=True)
    assert (await site.get("/api/state")).status == 401
    await sign_in(site, password="another password")
    site.gateway.users.remove("rohit")
    assert (await site.get("/api/state")).status == 401


async def test_other_websites_are_refused(site):
    await sign_in(site)
    for headers in ({}, {"Origin": "https://evil.example"}):
        assert (await site.post("/api/session", json={}, headers=headers)).status == 403
        with pytest.raises(WSServerHandshakeError) as error:
            await site.ws_connect("/api/screen", headers=headers)
        assert error.value.status == 403


async def test_staff_cannot_do_admin_things(site):
    await sign_in(site, "asha")
    assert (await site.post("/api/session", json={"install": True}, headers=site.here)).status == 403
    assert (await site.delete("/api/session?user=rohit", headers=site.here)).status == 403
    assert "sessions" not in await (await site.get("/api/state")).json()


async def test_files(site, config):
    await sign_in(site)
    form = FormData(quote_fields=False)
    form.add_field("file", b"hello", filename="Invoice 12.pdf")
    assert (await site.post("/api/files", data=form, headers=site.here)).status == 200
    assert [f["name"] for f in await (await site.get("/api/files")).json()] == ["Invoice 12.pdf"]
    response = await site.get("/api/files/Invoice%2012.pdf")
    assert await response.read() == b"hello"
    assert response.headers["Content-Disposition"].startswith("attachment")
    form = FormData(quote_fields=False)
    form.add_field("file", b"other", filename="Invoice 12.pdf")
    assert (await site.post("/api/files", data=form, headers=site.here)).status == 409
    form = FormData(quote_fields=False)
    form.add_field("file", b"x" * (2**20 + 1), filename="big.bin")
    assert (await site.post("/api/files", data=form, headers=site.here)).status == 413
    assert (await site.delete("/api/files/Invoice%2012.pdf", headers=site.here)).status == 200
    assert list(config.exports_dir.iterdir()) == []


async def test_files_cannot_escape_the_folder(site, config):
    await sign_in(site)
    secret = config.exports_dir.parent / "secret"
    secret.write_text("secret")
    (config.exports_dir / "link").symlink_to(secret)
    for name in ("..%2Fsecret", "%2e%2e%2fsecret", "..%5Csecret", "link", ".hidden"):
        assert (await site.get(f"/api/files/{name}")).status in (400, 404), name
    assert await (await site.get("/api/files")).json() == []


async def test_screen_relays_both_ways(site, config, tmp_path):
    await sign_in(site)
    path = tmp_path / "s.sock"

    async def echo(reader, writer):
        writer.write(b"hi " + await reader.read(100))
        await writer.drain()
        writer.close()

    server = await asyncio.start_unix_server(echo, str(path))
    session = Session("rohit", 1024, 640)
    session.socket = path
    site.gateway.sessions.active["rohit"] = session
    async with site.ws_connect("/api/screen", headers=site.here) as socket:
        await socket.send_bytes(b"there")
        assert (await socket.receive()).data == b"hi there"
    server.close()


async def test_session_limit_and_missing_tally(config):
    sessions = Sessions(config)
    with pytest.raises(SessionError, match="still being prepared"):
        await sessions.start("rohit", 1024, 640)
    sessions.ready.set()
    with pytest.raises(SessionError, match="not installed"):
        await sessions.start("rohit", 1024, 640)
    sessions.active["asha"] = Session("asha", 1024, 640)
    with pytest.raises(SessionError, match="in use"):
        await sessions.start("rohit", 1024, 640)


async def test_only_installed_versions_can_be_opened(config):
    sessions = Sessions(config)
    sessions.ready.set()
    with pytest.raises(SessionError, match="not installed any more"):
        await sessions.start("rohit", 1024, 640, version=r"C:\windows\system32\cmd.exe")


async def test_no_installing_while_others_work(config):
    config.max_sessions = 3
    sessions = Sessions(config)
    sessions.ready.set()
    sessions.active["asha"] = Session("asha", 1024, 640)
    with pytest.raises(SessionError, match="nobody else"):
        await sessions.start("rohit", 1024, 640, installing=True)


def test_windows_settings_cannot_open_the_port_to_others():
    env = appliance.environment({"port": 9000, "max_sessions": 3, "host": "0.0.0.0"})
    assert (env["ANYWHERE_HOST"], env["ANYWHERE_PORT"], env["MAX_SESSIONS"]) == ("127.0.0.1", "9000", "3")


def test_machine_identity_is_kept(tmp_path):
    path = tmp_path / "machine-id"
    path.touch()
    appliance.identity(path)
    first = path.read_text()
    appliance.identity(path)
    assert len(first) == 33 and path.read_text() == first


def test_linux_app_needs_no_root(monkeypatch):
    monkeypatch.setattr(appliance.os, "geteuid", lambda: 1000)
    assert appliance.as_user("python3", "-m", "anywhere") == ["python3", "-m", "anywhere"]
    ran = []
    monkeypatch.setattr(appliance.os, "execvpe", lambda program, command, _env: ran.append((program, command)))
    monkeypatch.setattr(appliance.sys, "argv", ["anywhere", "user", "list"])
    appliance.main()
    assert ran == [("python3", ["python3", "-m", "anywhere", "user", "list"])]
    monkeypatch.setattr(appliance.os, "geteuid", lambda: 0)
    assert appliance.as_user("python3")[:3] == ["setpriv", "--reuid", "tally"]


def test_finds_tally(config):
    sessions = Sessions(config)
    assert sessions.find_versions() == []
    folder = config.prefix / "drive_c" / "Program Files" / "TallyPrime"
    folder.mkdir(parents=True)
    (folder / "Tally.EXE").touch()
    os.utime(folder / "Tally.EXE", (1, 1))
    assert sessions.find_versions() == [r"C:\Program Files\TallyPrime\Tally.EXE"]
    newer = folder.with_name("TallyPrime 7")
    newer.mkdir()
    (newer / "tally.exe").touch()
    assert sessions.find_versions()[0] == r"C:\Program Files\TallyPrime 7\tally.exe"
    assert len(sessions.find_versions()) == 2
    (config.installer_dir / "Setup.exe").touch()
    assert sessions.find_installer() == r"I:\Setup.exe"


@pytest.mark.parametrize("folder", ["Accounts", "Program Files/Our Books 2026", "users/Public/My Tally"])
def test_finds_tally_in_any_folder_on_c(config, folder):
    place = config.prefix / "drive_c" / folder
    place.mkdir(parents=True)
    (place / "tally.exe").touch()
    (place / "tally.ini").write_text(f"Export Path=C:\\{folder.replace('/', chr(92))}\n")
    sessions = Sessions(config)
    sessions._map_drives()
    [program] = sessions.find_versions()
    sessions._connect_folders(program, 1)
    assert (place / "tally.ini").read_text() == "Export Path=E:\\\n"


def test_tally_on_other_drives(config):
    sessions = Sessions(config)
    # Everyone can upload to E:, so nothing there may be offered as Tally.
    (config.exports_dir / "tally.exe").touch()
    assert sessions.find_versions() == []
    near, far = config.data_dir / "Tally", config.data_dir / "a" / "b" / "c" / "d"
    for place in (near, far):
        place.mkdir(parents=True)
        (place / "tally.exe").touch()
    assert sessions.find_versions() == [r"T:\Tally\tally.exe"]
    installed = config.prefix / "drive_c" / "Tally"
    installed.mkdir()
    (installed / "tally.exe").touch()
    assert sessions.find_versions() == [r"C:\Tally\tally.exe"]


def test_installer_in_a_read_only_folder_runs_from_a_copy(config, monkeypatch):
    sessions = Sessions(config)
    (config.installer_dir / "Setup.exe").write_text("setup")
    assert sessions._runnable(r"I:\Setup.exe") == r"I:\Setup.exe"
    monkeypatch.setattr("anywhere.sessions.os.access", lambda *_: False)
    assert sessions._runnable(r"I:\Setup.exe") == r"C:\anywhere-setup\Setup.exe"
    assert (sessions.setup_copy / "Setup.exe").read_text() == "setup"


def test_read_only_screen_folder_in_wsl_is_covered(tmp_path, monkeypatch):
    def refuse(*_args):
        raise OSError(30, "Read-only file system")

    calls = []
    monkeypatch.setattr(appliance.Path, "chmod", refuse)
    monkeypatch.setattr(appliance.subprocess, "run", lambda command, **_: calls.append(command))
    appliance.screens(tmp_path / "screens")
    assert calls and calls[0][:3] == ["mount", "-t", "tmpfs"] and calls[0][-1] == str(tmp_path / "screens")


async def test_a_tally_that_ends_at_once_is_reported(site, monkeypatch):
    class Ended:
        returncode = 0

        async def wait(self):
            return 0

    session = Session("rohit", 1024, 640)
    session.app = session.xvnc = Ended()
    await site.gateway.sessions._watch(session)
    await sign_in(site)
    assert "closed by itself" in (await (await site.get("/api/state")).json())["note"]


def test_the_app_and_the_linux_system_agree_on_the_version():
    root = Path(__file__).parent.parent
    built = re.search(r"echo (\d+) > /etc/anywhere-system", (root / "wsl/build-root.sh").read_text())
    wanted = re.search(r'const SYSTEM: &str = "(\d+)"', (root / "desktop/src-tauri/src/main.rs").read_text())
    assert built[1] == wanted[1]


async def test_the_public_link_needs_an_authenticator_code(site):
    host = "calm-river-stone.trycloudflare.com"
    outside = {"Host": host, "Origin": f"https://{host}", "X-Forwarded-Proto": "https"}
    body = {"username": "rohit", "password": PASSWORD}
    assert (await site.post("/api/login", json=body, headers=outside)).status == 403
    assert (await site.post("/api/login", json=body | {"password": "nope"}, headers=outside)).status == 401
    secret = site.gateway.users.edit("rohit", two_factor=True)
    body["code"] = totp(secret, int(time.time()) // 30)
    assert (await site.post("/api/login", json=body, headers=outside)).status == 200


def test_only_an_admin_unlocks_the_desktop_app(tmp_path, monkeypatch, capsys):
    users = Users(tmp_path / "users.json")
    users.set("asha", PASSWORD)
    users.set("rohit", PASSWORD, admin=True)
    secret = users.set("second", PASSWORD, admin=True, two_factor=True)
    monkeypatch.setenv("ANYWHERE_STATE", str(tmp_path))

    def check(name, password, code=""):
        monkeypatch.setattr("sys.argv", ["anywhere", "user", "check", name])
        monkeypatch.setattr("sys.stdin", io.StringIO(f"{password}\n{code}\n"))
        cli.main()
        return capsys.readouterr().out.strip()

    assert check("rohit", PASSWORD) == "ok"
    assert check("rohit", "wrong") == check("rohit", "") == check("nobody", PASSWORD) == "bad"
    assert check("asha", PASSWORD) == "staff"
    assert check("asha", "wrong") == "bad"
    assert check("second", PASSWORD) == check("second", PASSWORD, "000000x") == "code"
    assert check("second", PASSWORD, totp(secret, int(time.time()) // 30)) == "ok"


def test_a_key_is_saved_only_after_a_right_code(tmp_path, monkeypatch, capsys):
    users = Users(tmp_path / "users.json")
    users.set("rohit", PASSWORD, admin=True)
    monkeypatch.setenv("ANYWHERE_STATE", str(tmp_path))

    def run(*args, line=""):
        monkeypatch.setattr("sys.argv", ["anywhere", "user", *args])
        monkeypatch.setattr("sys.stdin", io.StringIO(line + "\n"))
        cli.main()
        return capsys.readouterr().out

    made = json.loads(run("key", "rohit"))
    assert made["key"] in made["link"] and users.check("rohit", PASSWORD) == "ok"
    code = totp(made["key"], int(time.time()) // 30)
    for wrong in ("", "12345", f"{(int(code) + 1) % 1_000_000:06d}"):
        with pytest.raises(SystemExit):
            run("confirm", "rohit", line=f"{made['key']} {wrong}")
    assert users.check("rohit", PASSWORD) == "ok"
    run("confirm", "rohit", line=f"{made['key']} {code}")
    assert users.check("rohit", PASSWORD) == "code" and users.check("rohit", PASSWORD, code) == "ok"


INI = (
    ";;Specify location of Data files\r\nData=C:\\Users\\Public\\TallyPrime\\data\r\n"
    ";;Export Path=old\r\nConfig=C:\\Program Files\\TallyPrime\r\n"
    "Export Path=C:\\Program Files\\TallyPrime\r\nWidth=1536"
)


@pytest.fixture
def tally(config):
    """A newly installed Tally, and a function that prepares it like opening it does."""
    sessions = Sessions(config)
    sessions._map_drives()
    folder = config.prefix / "drive_c" / "Program Files" / "TallyPrime"
    folder.mkdir(parents=True)
    ini = folder / "Tally.ini"
    ini.write_bytes(INI.encode())

    def opened(versions=1):
        sessions._connect_folders(r"C:\Program Files\TallyPrime\tally.exe", versions)
        return ini.read_bytes().decode()

    opened.ini = ini
    return opened


def test_new_tally_gets_our_folders_once(tally):
    wanted = INI.replace(r"Data=C:\Users\Public\TallyPrime\data", "Data=T:\\").replace(
        "\nExport Path=C:\\Program Files\\TallyPrime", "\nExport Path=E:\\"
    )
    assert tally() == wanted
    assert tally.ini.with_name("tally.ini.original").read_bytes().decode() == INI
    # What people choose afterwards stays, even if it is what Tally started with.
    tally.ini.write_bytes(INI.encode())
    assert tally() == INI


def test_tally_folders_that_someone_chose_stay(tally):
    chosen = INI.replace(r"C:\Users\Public\TallyPrime\data", r"T:\2026").replace(
        "\nExport Path=C:\\Program Files\\TallyPrime", "\nExport Path=T:\\out"
    )
    tally.ini.write_bytes(chosen.encode())
    assert tally() == chosen


def test_companies_on_c_do_not_disappear(tally, config):
    (config.prefix / "drive_c" / "users" / "Public" / "TallyPrime" / "Data" / "10000").mkdir(parents=True)
    text = tally()
    assert "Data=C:\\Users" in text and "Export Path=E:\\" in text


def test_second_version_does_not_open_the_companies_of_the_first(tally):
    text = tally(versions=2)
    assert "Data=C:\\Users" in text and "Export Path=E:\\" in text


def test_drives_that_are_not_ours_are_not_used(tally, config, tmp_path):
    drive = config.prefix / "dosdevices" / "e:"
    drive.unlink()
    drive.symlink_to(tmp_path)
    assert "Export Path=C:" in tally()


def test_tally_opens_without_an_ini(tally):
    tally.ini.unlink()
    with pytest.raises(FileNotFoundError):
        tally()  # the test can't read it; connecting itself had nothing to do
    assert not tally.ini.with_name("tally.ini.original").exists()
