# Anywhere for Tally

Use your own licensed Tally from any browser: Windows, Linux, macOS, Android or iPhone, at the office or away. Free and open source.

Tally runs on one computer that you own. Everything else is just a browser. Your company data and your licence stay on your side; only the picture of the screen and your key presses travel.

![TallyPrime in a browser, in Educational mode with a demo company](docs/images/desktop.png)

**[Download for Windows](https://github.com/rohitsingal1/anywhere-for-tally/releases)** · [Windows guide](docs/windows.md) · [WhatsApp community](https://chat.whatsapp.com/JXnb4ZMEYtU5R2rZ6OZtVe) · [Email](mailto:exportnook@gmail.com)

> **Status: beta.** TallyPrime 7.2.1 installs and runs in our tests in Educational mode, with two people at once. Licence activation hasn't been tested yet. Try it on a **copy** of your data first and please report what you find.

## Screenshots

| Set up in the Windows app | Your folders inside Tally |
| --- | --- |
| ![Home page of the Windows app: add an admin, install Tally, open Tally](docs/images/app-home.png) | ![Folders page: Company data is drive T:, exports are E:, setup files are I:](docs/images/app-folders.png) |

| Turn on access from anywhere | Lock it with a code |
| --- | --- |
| ![The switch is on and shows a web address to copy](docs/images/app-access.png) | ![QR code for an authenticator app and a box for the 6-digit code](docs/images/app-code.png) |

On a phone, carry on where you stopped, then turn it sideways:

<p>
<img src="docs/images/phone-continue.png" width="180" alt="Phone: Tally is running, just as you left it">
<img src="docs/images/phone-upright.png" width="180" alt="Phone held upright, with Tally and its keys">
<img src="docs/images/phone.png" width="480" alt="Phone held sideways, with a row of Tally keys">
</p>

## How it works

```
 Phone / Mac / Linux / Windows browser
                 │  https
        Cloudflare Tunnel (no open ports on your router)
                 │
   Your always-on computer: this project + Tally (in Wine) + your data
                 │  office network, if you use a Gold licence server
        Your Tally licence server
```

## Windows: one-click app

For 64-bit Windows 10 (2004 or later) or 11. No Docker and no Cloudflare account needed.

1. [Download](https://github.com/rohitsingal1/anywhere-for-tally/releases) and run the installer, then press **Set up**. Windows may ask for permission and one restart.
2. Add an admin user. This is the name and password for the browser.
3. Choose Tally's setup file, open the browser and install Tally.
4. In Tally, set the company data path to `T:\`.
5. For use outside the office, turn on the authenticator code for each user, then the switch **Access from anywhere**.

A fixed address on your own domain is **optional**. Details: [docs/windows.md](docs/windows.md). To build the installer yourself, run `scripts/package.sh`.

## What you need

- A Tally licence. This project contains no Tally code, no crack and no licence workaround.
- An always-on x86-64 computer: Windows with the app above, or Linux with Docker. Docker on an Intel Mac should work but is untested. Apple Silicon Macs and Raspberry Pi can't be the host, though they work fine as viewers.
- Only for a permanent address: a free Cloudflare account and a domain on it.

### Your licence and remote use

Tally's rules, not this project's. Read them yourself and ask Tally if unsure:

- Reaching Tally through remote-screen technology counts as a **Tally Virtual User (TVU)**. Silver includes 1 and Gold includes 10; you can buy more. [Tally's TVU FAQ](https://help.tallysolutions.com/tally-prime/connected-services/tally-virtual-user-tvu-faq/)
- A Gold licence is for machines on the same office network. Joining networks by VPN to share it is not supported. Here Tally always runs inside your office network, so keep this computer on the same network as the licence server. [Licensing best practices](https://help.tallysolutions.com/licensing-best-practices/)
- Set `MAX_SESSIONS` to what you are entitled to.

## Linux with Docker

```sh
git clone https://github.com/rohitsingal1/anywhere-for-tally
cd anywhere-for-tally
cp .env.example .env        # then edit it: PUID, PGID, MAX_SESSIONS, DATA_DIR
cp ~/Downloads/setup.exe installer/   # Tally's own installer, from tallysolutions.com

docker compose up -d --build
docker compose exec app anywhere user add owner --admin --2fa
```

1. Open <http://localhost:8080>, sign in and choose **Run the Tally installer**.
2. When it finishes, choose **Open Tally**.
3. Set up the licence once; it applies to every user. For Gold, pick *Use License from Network* and type the licence server's IP address and port.
4. Point Tally's data path at drive **T:**, which is your `DATA_DIR`.

If your data is on a Windows PC, read [docs/data-on-windows.md](docs/data-on-windows.md) first.

### Reach it from anywhere

**Quick trial**, with a random address that stops when you press Ctrl+C:

```sh
docker compose --profile trial up
```

**Permanent address (optional):**

1. In the Cloudflare dashboard, create a Tunnel and copy its token into `TUNNEL_TOKEN` in `.env`.
2. Add a public hostname such as `books.example.com` with the service `http://app:8080`.
3. **Add a Cloudflare Access application for that hostname** and allow only your team's email addresses. Strangers then never even see the sign-in page. Please don't skip this: these are your books.
4. `docker compose --profile tunnel up -d`

On a phone, open the address and choose *Add to Home screen* to get an app icon. Tally is easiest to read with the phone held sideways.

## Everyday use

| You want to | Do this |
| --- | --- |
| Leave and come back later | Close the tab. Tally keeps running, and you can continue on another device. |
| Finish | Quit Tally from inside. That frees the session for someone else. |
| Press F-keys and shortcuts on a phone | Tap **Keys**. Ctrl, Alt and Shift stay on for the next key. |
| Use Esc, Ctrl+N or Ctrl+W on a computer | Use **Full screen** in Chrome or Edge, or the browser takes them. |
| Get a PDF or Excel file out | Export to drive **E:**, then open **Files**. |
| Print | Export to PDF, download it, and print from your device. |
| Paste a GSTIN or narration | **Type text** |

Managing people:

```sh
docker compose exec app anywhere user add asha        # also resets a password
docker compose exec app anywhere user remove asha
docker compose exec app anywhere user list
```

## Good to know

- **Quit Tally before you stop, update or restart the container.** Otherwise it is like pulling the plug on a PC.
- **Keep taking backups with Tally's own backup.** This project does not back up your data.
- **Everyone who signs in shares one Windows environment,** including the Exports folder and access to the data folder. Use it for a team you trust, and use Tally's own user security to limit who sees what.
- Cloudflare decrypts traffic at its edge, as with any site behind it.
- Printing straight to an office printer isn't supported yet.

More: [how it works](docs/how-it-works.md) · [data on a Windows PC](docs/data-on-windows.md) · [contributing](CONTRIBUTING.md) · [security](SECURITY.md)

## Help and contact

Free, with your support: feedback, bug reports and ideas keep it going.

- [WhatsApp community](https://chat.whatsapp.com/JXnb4ZMEYtU5R2rZ6OZtVe)
- Email: [exportnook@gmail.com](mailto:exportnook@gmail.com)
- More free apps: [apps.ecombites.com](https://apps.ecombites.com/)

Please leave out passwords, licence details and company data.

## Licence

[MIT](LICENSE) for this project's code.

The Windows installer also contains a small Ubuntu system. Its packages keep their own licences and are unchanged, except that Wine's debug data is removed. Among them are Wine (LGPL, from [WineHQ](https://dl.winehq.org/wine/source/)), TigerVNC and Openbox (GPL) and noVNC (MPL), with sources at [Ubuntu](https://packages.ubuntu.com/source/noble/), and [cloudflared](https://github.com/cloudflare/cloudflared) (Apache 2.0). Their licence texts are in `/usr/share/doc` inside it. [wsl/build-root.sh](wsl/build-root.sh) shows exactly how it is put together. It contains no Tally software.

This is an independent project, not affiliated with or endorsed by Tally Solutions. Tally and TallyPrime are trademarks of their owner and are used here only to say what the software works with.
