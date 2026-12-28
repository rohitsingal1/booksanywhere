# BooksAnywhere

Use your own licensed accounting software from any browser: Windows, Linux, macOS, Android or iPhone, at the office or away. **Works with TallyPrime.** Free and open source.

Tally runs on one computer that you own. Everything else is just a browser. Your company data and your licence stay on your side; only the picture of the screen and your key presses travel.

![TallyPrime in a browser, in Educational mode with a demo company](docs/images/desktop.png)

**[Download for Windows or Linux](https://github.com/rohitsingal1/booksanywhere/releases)** · [Windows guide](docs/windows.md) · [Linux app guide](docs/linux-app.md) · [Docker guide](docs/linux.md) · [WhatsApp community](https://chat.whatsapp.com/JXnb4ZMEYtU5R2rZ6OZtVe) · [Email](mailto:exportnook@gmail.com)

> [!IMPORTANT]
> **Status: beta.** TallyPrime 7.2.1 installs and runs in our tests in Educational mode, with two people at once. Licence activation hasn't been tested yet. Try it on a **copy** of your data first and please report what you find.

## Why BooksAnywhere?

- **No monthly fee to us.** Tally runs on a computer you already own, instead of a rented cloud server. You still need your own Tally licence.
- **Your data stays on your computer.** Company files are not uploaded to a hosting company.
- **Works on a Mac, iPhone, iPad or Android phone.** They need only a browser, with nothing to install.
- **Nothing to change on your router.** Access from anywhere uses a Cloudflare Tunnel, so you need no static IP address or port forwarding.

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

1. [Download](https://github.com/rohitsingal1/booksanywhere/releases) and run the installer, then press **Set up**. Windows may ask for permission and one restart.
2. Add an admin user. This is the name and password for the browser.
3. Choose Tally's setup file, open the browser and install Tally.
4. Open Tally. Its company data path should already be `T:\`, your own folder. If not, set it.
5. For use outside the office, turn on the authenticator code for each user, then the switch **Access from anywhere**.

A fixed address on your own domain is **optional**. Details: [docs/windows.md](docs/windows.md). To build the installer yourself, run `scripts/package.sh`.

## Linux: the same app

For 64-bit Ubuntu 24.04, Linux Mint 22, Debian 12 or later. No Docker needed. [Download](https://github.com/rohitsingal1/booksanywhere/releases) the `.deb`, then:

```sh
sudo apt install ./booksanywhere_*_amd64.deb
```

Open **BooksAnywhere** from the menu, press **Set up**, and carry on as on Windows from step 2. Details: [docs/linux-app.md](docs/linux-app.md). On other Linux systems, such as Fedora, use the [AppImage](docs/linux-app.md#appimage). For a server without a desktop, use Docker, below.

## What you need

- A Tally licence. This project contains no Tally code, no crack and no licence workaround.
- An always-on x86-64 computer: Windows or Linux with the app above, or Linux with Docker. Docker on an Intel Mac should work but is untested. Apple Silicon Macs and Raspberry Pi can't be the host, though they work fine as viewers.
- Only for a permanent address: a free Cloudflare account and a domain on it.

### Your licence and remote use

Tally's rules, not this project's. Read them yourself and ask Tally if unsure:

- BooksAnywhere shows you the screen of a computer that runs Tally. Tally counts using it through RDP, Citrix, cloud "or any other similar technologies" as a **Tally Virtual User (TVU)**, so expect to need one for each person using it at the same time. Silver includes 1 and Gold includes 10; you can buy more. This is not the same as Tally's own *Remote Access* or *Reports on Browser*. [Tally's TVU FAQ](https://help.tallysolutions.com/tally-prime/connected-services/tally-virtual-user-tvu-faq/)
- **One business only.** TVUs are for people of the business that owns the licence. Don't use one licence to serve other businesses, sister companies or clients, and don't rent out access. Each business needs its own licence.
- Silver is for one person at a time. Above your TVU limit, Tally says it opens in Educational mode. That is Tally's limit, not a fault here.
- A Gold licence is for machines on the same office network. Joining networks by VPN to share it is not supported. Here Tally always runs inside your office network, so keep this computer on the same network as the licence server. [Licensing best practices](https://help.tallysolutions.com/licensing-best-practices/)
- Keep the number of people at once within what you are entitled to: **People at once** in the app, `MAX_SESSIONS` with Docker. It starts at 1, and the next person is asked to wait.

## Linux with Docker

```sh
git clone https://github.com/rohitsingal1/booksanywhere
cd booksanywhere
cp .env.example .env                  # then edit it
cp ~/Downloads/setup.exe installer/   # Tally's own installer, from tallysolutions.com
docker compose up -d --build
docker compose exec app anywhere user add owner --admin --2fa
```

Open <http://localhost:8080>, sign in, choose **Run the Tally installer**, then **Open Tally**. The rest, including access from anywhere, updates and problems, is in the [Linux guide](docs/linux.md).

## Everyday use

| You want to | Do this |
| --- | --- |
| Leave and come back later | Close the tab. Tally keeps running, and you can continue on another device. |
| Finish | Quit Tally from inside. That frees the session for someone else. |
| Press F-keys and shortcuts on a phone | Tap **Keys**. Ctrl, Alt and Shift stay on for the next key. |
| Use Esc, Ctrl+N or Ctrl+W on a computer | Use **Full screen** in Chrome or Edge, or the browser takes them. |
| Get a PDF or Excel file out | Export to drive **E:**, then open **Files**. |
| Print | Export to PDF, download it, and print from your device. With the Linux app, Tally can also print to the [printers of the computer it runs on](docs/linux-app.md#print). |
| Paste a GSTIN or narration | **Type text** |

## Good to know

- **Quit Tally before you stop, update or restart the container.** Otherwise it is like pulling the plug on a PC.
- **Keep taking backups with Tally's own backup.** This project does not back up your data.
- **Everyone who signs in shares one Windows environment,** including the Exports folder and access to the data folder. Use it for a team you trust, and use Tally's own user security to limit who sees what.
- Cloudflare decrypts traffic at its edge, as with any site behind it.
- Printing straight to an office printer works only with the Linux app, not yet with the Windows app or Docker.

More: [how it works](docs/how-it-works.md) · [data on a Windows PC](docs/data-on-windows.md) · [development](docs/development.md) · [contributing](docs/CONTRIBUTING.md) · [security](docs/SECURITY.md)

## Help and contact

Free, with your support: feedback, bug reports and ideas keep it going.

- [WhatsApp community](https://chat.whatsapp.com/JXnb4ZMEYtU5R2rZ6OZtVe)
- Email: [exportnook@gmail.com](mailto:exportnook@gmail.com)
- More free apps: [apps.ecombites.com](https://apps.ecombites.com/)

Please leave out passwords, licence details and company data.

## Licence

Copyright © 2026 Rohit Singal.

BooksAnywhere is free software under the [GNU Affero General Public License](LICENSE), version 3 or later. You may use, share and change it, also in a business. If you give a changed version to others, or let them use it over a network, you must offer them its source code under the same licence. It comes with no warranty.

The Windows installer and the Linux packages also contain a small Ubuntu system. Its packages keep their own licences and are unchanged, except that Wine's debug data and parts nobody needs here (3D drivers, video codecs, scanners) are removed. Among them are Wine (LGPL, from [WineHQ](https://dl.winehq.org/wine/source/)), TigerVNC and Openbox (GPL) and noVNC (MPL), with sources at [Ubuntu](https://packages.ubuntu.com/source/noble/), and [cloudflared](https://github.com/cloudflare/cloudflared) (Apache 2.0). Their licence texts are in `/usr/share/doc` inside it. [wsl/build-root.sh](wsl/build-root.sh) and [wsl/trim.sh](wsl/trim.sh) show exactly how it is put together. It contains no Tally software.

BooksAnywhere is an independent project, not affiliated with or endorsed by Tally Solutions. Tally and TallyPrime are trademarks of their owner and are used here only to say what the software works with.
