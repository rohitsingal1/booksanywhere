"""Command line: `anywhere serve` and `anywhere user ...`."""

from __future__ import annotations

import argparse
import getpass
import json
import sys
from urllib.parse import quote

from anywhere import __version__
from anywhere.config import Config
from anywhere.users import Users, new_secret


def _password() -> str:
    if not sys.stdin.isatty():
        return sys.stdin.readline().rstrip("\n")
    first = getpass.getpass("New password: ")
    if first != getpass.getpass("Again: "):
        sys.exit("The two passwords don't match.")
    return first


def _link(name: str, secret: str) -> str:
    label = quote(f"BooksAnywhere:{name}")
    return f"otpauth://totp/{label}?secret={secret}&issuer={quote('BooksAnywhere')}"


def main() -> None:
    parser = argparse.ArgumentParser(prog="anywhere", description="Use your own Tally from any device.")
    parser.add_argument("--version", action="version", version=__version__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("serve", help="start the web gateway")
    user = commands.add_parser("user", help="manage who can sign in").add_subparsers(dest="action", required=True)
    for action, text in (("add", "add a user, or reset an existing one"), ("remove", "remove a user")):
        sub = user.add_parser(action, help=text)
        sub.add_argument("name")
        if action == "add":
            sub.add_argument("--admin", action="store_true", help="may install Tally and close other sessions")
            sub.add_argument(
                "--2fa", dest="two_factor", action="store_true", help="require an authenticator app code"
            )
    edit = user.add_parser("edit", help="change a user; a new password is read from standard input")
    edit.add_argument("name")
    edit.add_argument("--password", action="store_true", help="set a new password")
    edit.add_argument("--admin", action=argparse.BooleanOptionalAction, help="admin rights")
    edit.add_argument("--2fa", dest="two_factor", action=argparse.BooleanOptionalAction, help="authenticator code")
    key = user.add_parser("key", help="for programs: make an authenticator key, without saving it")
    key.add_argument("name")
    confirm = user.add_parser(
        "confirm", help="for programs: read 'KEY CODE' and save the key if the code is right"
    )
    confirm.add_argument("name")
    check = user.add_parser(
        "check", help="for programs: read a password and a code, a line each, and say whether that is an admin"
    )
    check.add_argument("name")
    listing = user.add_parser("list", help="list users")
    listing.add_argument("--json", action="store_true", help="for programs")
    args = parser.parse_args()

    config = Config()
    if args.command == "serve":
        from anywhere.server import run

        run(config)
        return

    users = Users(config.state_dir / "users.json")
    if args.action in ("add", "edit"):
        try:
            if args.action == "add":
                secret = users.set(args.name, _password(), admin=args.admin, two_factor=args.two_factor)
            else:
                password = _password() if args.password else ""
                secret = users.edit(args.name, password=password, admin=args.admin, two_factor=args.two_factor)
        except ValueError as error:
            sys.exit(str(error))
        print(f"Saved {args.name}.")
        if secret:
            print("Add this key to an authenticator app (Google Authenticator, Aegis, ...):")
            print(f"  Key:  {secret}")
            print(f"  Link: {_link(args.name, secret)}")
    elif args.action == "key":
        secret = new_secret()
        print(json.dumps({"key": secret, "link": _link(args.name, secret)}))
    elif args.action == "confirm":
        secret, _, code = sys.stdin.readline().strip().partition(" ")
        try:
            right = users.confirm(args.name, secret, code)
        except ValueError as error:
            sys.exit(str(error))
        if not right:
            sys.exit("That code didn't match. Type the newest one, and check the clocks of the phone and PC.")
        print(f"{args.name} now needs a code to sign in.")
    elif args.action == "check":
        password, code = (sys.stdin.readline().rstrip("\r\n") for _ in range(2))
        answer = users.check(args.name, password, code)
        if answer != "bad" and not users.load()[args.name]["admin"]:
            answer = "staff"
        print(answer)
    elif args.action == "remove":
        if users.only_admin(args.name):
            sys.exit("This is the only admin. Make someone else an admin first.")
        print(f"Removed {args.name}." if users.remove(args.name) else f"No user called {args.name}.")
    elif args.json:
        listed = [
            {"name": name, "admin": bool(data["admin"]), "two_factor": bool(data.get("totp"))}
            for name, data in sorted(users.load().items())
        ]
        print(json.dumps(listed))
    else:
        for name, data in sorted(users.load().items()):
            print(name + (" (admin)" if data["admin"] else "") + (" (2FA)" if data.get("totp") else ""))
