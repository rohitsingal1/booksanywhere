# The Windows app

For a 64-bit Windows 10 (version 2004 or later) or Windows 11 computer that stays on. It needs no Docker. The app installs a small Linux system with Wine and this project's server into WSL, the Linux support that comes with Windows.

## Set up

1. Run `booksanywhere_<version>_x64-setup.exe`. Windows may warn because the file isn't signed: choose *More info*, then *Run anyway*.
2. Press **Set up**. If WSL is off, Windows asks for permission and may need one restart. Setup carries on after you sign in again.
3. On **Home**, add an admin user. The browser buttons stay off until there is one.
4. Press **Choose file**, pick the installer from Tally's website, then **Open browser to install**. Sign in and choose **Run the Tally installer**. If a "File not found" box appears near the end, press OK: Tally only wanted to refresh the desktop icons.
5. Open Tally and activate your licence. A new Tally already keeps companies on `T:\` and exports to `E:\`, which are your own folders. Check this before you create a company, and set it in Tally if it isn't so. The **Folders** page explains the drive letters.

If port 8080 is taken, the app says so and offers a free one.

Closing the window keeps the server running. To stop it, right-click the icon near the clock. That needs an [admin](#the-lock).

If Tally closes by itself, look in `%APPDATA%\com.ecombites.booksanywhere\server.log`.

## The lock

The app window is locked, so that nobody else at this computer can change your users or settings. Any admin from the **Users** list can unlock it with their name and password, and their authenticator code if they use one. It locks again with the **Lock** button, when you close the window, and after 10 minutes without use.

While it is locked, people can start the server, open Tally in the browser and read the help. Only an admin can stop or quit the server, choose a Tally setup file, or change anything else. Until there is a first admin, nothing is locked.

**What the lock can't do:** someone who uses the same Windows account can still open your data folder in Explorer, or reset a password with the command below. If others use this PC, give them their own Windows account without administrator rights.

**Forgot the only admin's password?** Open *Command Prompt* in the Windows account that runs the app, and set a new one (here for `owner`):

```bat
wsl -d BooksAnywhere -u root --cd / --exec /usr/local/bin/anywhere user edit owner --password
```

If the phone with the authenticator app is lost too, add `--no-2fa` at the end.

## Access from anywhere

1. Under **Users**, edit your own user and turn on the authenticator code. When you save, a QR code appears: scan it with an app such as Google Authenticator, then type the code the app shows. It turns on only when that code is right. Do the same for everyone who needs access from outside.
2. Open **Access from anywhere** and turn the switch on. After about 20 seconds an address ending in `trycloudflare.com` appears.
3. Copy it and send it to your team. It opens in any browser.

No Cloudflare account is needed. The address changes each time the server or the switch restarts, so send the new one then. The switch doesn't disturb open Tally sessions. Signing in through this address always needs the password and the code. Cloudflare passes the traffic on and could technically read it, and it gives no uptime promise for this free service.

For a fixed address on your own domain, use a Cloudflare Tunnel token instead: **Settings** explains the steps.

## Update Tally

1. Take a Tally backup. A newer Tally may convert company data so that the older one can't open it.
2. Ask everyone to quit Tally.
3. On **Home**, press **Choose file**, pick the newer installer, then **Open browser to install**. Install into the same folder.

## Keep several versions

Run each version's installer and give each its own folder, such as `C:\Program Files\TallyPrime 7`. When there is more than one, the start page shows a **Tally version** list. Set a separate data folder on T: for each version in Tally, because of the conversion mentioned above.

## Good to know

- Install Tally on `C:`, in a folder with any name. On `T:` it is found only if there is none on `C:`, up to three folders deep, and its folders aren't set by themselves. On `E:` it is never used, because everyone who signs in can put files there.
- Don't open the same company here and in Tally on Windows at the same time. File locks between the two haven't been tested.
- People who sign in can reach the three chosen folders, not the rest of the PC.
- Tally ties its licence to the machine. Whether it stays activated in WSL after restarts hasn't been tested yet.
- Uninstalling keeps the server and the Tally in it, unless you choose to delete them. Surrender the licence in Tally before you delete them.
