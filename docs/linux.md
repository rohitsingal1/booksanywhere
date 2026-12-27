# Linux with Docker

With a desktop on that computer, the [Linux app](linux-app.md) is simpler. Docker suits a server without one.

For an x86-64 computer that stays on, with Docker and its Compose plugin (`docker compose version` should answer). Put `sudo` before the `docker` commands if your user isn't in the `docker` group.

## Set up

```sh
git clone https://github.com/rohitsingal1/booksanywhere
cd booksanywhere
cp .env.example .env
cp ~/Downloads/setup.exe installer/   # Tally's own installer, from tallysolutions.com
```

Edit `.env`:

| Setting | Meaning |
| --- | --- |
| `PUID`, `PGID` | Your user and group. `id -u` and `id -g` show them. |
| `MAX_SESSIONS` | How many people may use Tally at once. Keep to your licence. |
| `DATA_DIR` | Where your company data is. This is drive T: inside Tally. |
| `PORT` | Change it if something else already uses 8080. |

Then start it and add yourself:

```sh
docker compose up -d --build          # the first build downloads about 1 GB
docker compose exec app anywhere user add owner --admin --2fa
```

1. Open <http://localhost:8080>, sign in and choose **Run the Tally installer**. If a "File not found" box appears near the end, press OK: Tally only wanted to refresh the desktop icons.
2. When it finishes, go **Home** and choose **Open Tally**. If the installer is still open, choose **Force close** first.
3. Set up the licence once; it applies to every user. For Gold, pick *Use License from Network* and type the licence server's IP address and port.
4. Check that Tally's data path is `T:\`. It is set the first time you open Tally; if it isn't, set it there.

If your data is on a Windows PC, read [data-on-windows.md](data-on-windows.md) first.

## Reach it from anywhere

**Quick trial**, with a random address that stops when you press Ctrl+C. Only users with an authenticator code (`--2fa`) can sign in through it:

```sh
docker compose --profile trial up
```

**Permanent address (optional):**

1. In the Cloudflare dashboard, create a Tunnel and copy its token into `TUNNEL_TOKEN` in `.env`.
2. Add a public hostname such as `books.example.com` with the service `http://app:8080`.
3. **Add a Cloudflare Access application for that hostname** and allow only your team's email addresses. Strangers then never even see the sign-in page. Please don't skip this: these are your books.
4. `docker compose --profile tunnel up -d`

On a phone, open the address and choose *Add to Home screen* to get an app icon. Tally is easiest to read with the phone held sideways.

## People

```sh
docker compose exec app anywhere user add asha --2fa  # also resets a password
docker compose exec app anywhere user remove asha
docker compose exec app anywhere user list
```

## Update, stop, remove

Ask everyone to quit Tally first.

```sh
git pull && docker compose up -d --build   # update BooksAnywhere
docker compose down                        # stop; Tally, its licence and the users stay
```

To update Tally, put the newer installer in `installer/` and choose **Run the Tally installer** again. The newest file there is the one that runs.

`docker compose down -v` also deletes Tally and the users. Surrender the licence in Tally before that. Your company data in `DATA_DIR` stays.

## If something is wrong

- `docker compose logs app` shows what the server says.
- **"port is already allocated"**: set another `PORT` in `.env` and run `docker compose up -d` again.
- **A folder "is not writable"** in the log: set `PUID` and `PGID` to the folder's owner.

## What has been tested

TallyPrime 7.2.1 with Wine 11 installs and opens in Educational mode in the same Ubuntu 24.04 system the `Dockerfile` describes, and a stand-in program passes the two-person browser test. That was in an unprivileged sandbox, not yet in Docker itself. Licence activation hasn't been tested.
