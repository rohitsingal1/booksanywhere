# How it works

1. `anywhere serve` is a small Python web server. It checks who you are and starts a session.
2. Each session gets its own virtual screen (TigerVNC's `Xvnc`) and its own Windows desktop inside Wine, where `tally.exe` runs.
3. The browser shows that screen with [noVNC](https://github.com/novnc/noVNC) over one WebSocket. The screen listens only on a private socket file, never on a network port.
4. `cloudflared` connects out to Cloudflare, so nothing is opened on your router.

## Why everybody shares one Wine prefix

Giving each user a separate Wine prefix looks tidier, but it is dangerous here. Windows programs protect files by asking for exclusive access. Wine only honours that between programs **in the same prefix**. Measured with Wine 9.0 (`tests/wine_locking/run.sh`); with 11.0, only the one-prefix exclusive case was rechecked, by the browser test:

| Two users open the same file | Separate prefixes | One prefix |
| --- | --- | --- |
| Exclusive open | Both allowed | Second refused, as on Windows |
| Byte-range lock | Second refused | Second refused |

So all sessions run in one prefix, as users of a Windows terminal server do. The price is that users aren't isolated from each other by the operating system.

## Settings

All settings are in [`.env.example`](../.env.example). `TALLY_EXE` can name the program directly, for example `C:\Program Files\TallyPrime\tally.exe`, if the search picks the wrong one.

## Without Docker

On Ubuntu 24.04 you can use an existing Wine set-up that already has Tally. This route is less tested.
TallyPrime 7.2.1 needs a newer Wine than Ubuntu's 9.0, which crashes at start: install 11.0 from [WineHQ](https://gitlab.winehq.org/wine/wine/-/wikis/Debian-Ubuntu) first.

```sh
sudo apt install tigervnc-standalone-server xauth openbox novnc python3-venv
python3 -m venv .venv && .venv/bin/pip install .
.venv/bin/anywhere user add rohit --admin
WINEPREFIX=~/.wine .venv/bin/anywhere serve
```

Close any Tally you opened by hand first. Drives T:, E: and I: are added only if those letters are free.
