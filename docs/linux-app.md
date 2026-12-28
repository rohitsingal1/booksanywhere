# The Linux app

For a 64-bit Linux computer with a desktop that stays on: Ubuntu 24.04, Linux Mint 22, Debian 12 or later, and others with the [AppImage](#appimage). It needs no Docker. The app installs a small Linux system with Wine and this project's server into your home folder and runs it in a sandbox, as you, without administrator rights.

## Set up

1. Download `booksanywhere_<version>_amd64.deb` and install it:
   ```sh
   sudo apt install ./booksanywhere_*_amd64.deb
   ```
2. Open **BooksAnywhere** from the menu and press **Set up**. It takes a minute or two.
3. On **Home**, add an admin user. The browser buttons stay off until there is one.
4. Press **Choose file**, pick the installer from Tally's website, then **Open browser to install**. Sign in and choose **Run the Tally installer**. If a "File not found" box appears near the end, press OK: Tally only wanted to refresh the desktop icons.
5. Open Tally and activate your licence. A new Tally already keeps companies on `T:\` and exports to `E:\`, which are your own folders. Check this before you create a company, and set it in Tally if it isn't so. The **Folders** page explains the drive letters.

If port 8080 is taken, the app says so and offers a free one.

Closing the window keeps the server running. To stop it, right-click the icon near the clock, or use **Settings**, **Stop the server and quit**. Both need an [admin](#the-lock). Some desktops, such as GNOME without its AppIndicator extension, show no icon: open the app again to get the window back.

Access from anywhere, updating Tally and keeping several versions work as in the [Windows guide](windows.md#access-from-anywhere).

## The lock

The app window is locked, so that nobody else at this computer can change your users or settings. Any admin from the **Users** list can unlock it with their name and password, and their authenticator code if they use one. It locks again with the **Lock** button, when you close the window, and after 10 minutes without use.

While it is locked, people can start the server, open Tally in the browser and read the help. Only an admin can stop or quit the server, choose a Tally setup file, or change anything else. Until there is a first admin, nothing is locked.

**What the lock can't do:** someone who uses the same account on this computer can still open your data folder, or reset the users as below. If others use this computer, give them their own account.

**Forgot the only admin's password?** Put the list of users aside, then restart the computer. The app then asks for a first admin again, and you add the others anew. Tally, its licence and your data stay.

```sh
cd ~/.local/share/BooksAnywhere-server/home/state && mv users.json users-old.json
```

## AppImage

For systems that don't use `.deb` packages, such as Fedora, openSUSE or Arch. On Ubuntu and Linux Mint use the `.deb`: they block the app's sandbox unless an installed package allows it, and an AppImage installs nothing.

1. Install `bubblewrap` with your system's software manager. Many desktops already have it.
2. Put the file where it can stay, because the app starts from there when you sign in. Then allow it to run, and open it:
   ```sh
   chmod +x booksanywhere_*_amd64.AppImage
   ./booksanywhere_*_amd64.AppImage
   ```
3. Continue with step 2 above.

To update, quit the app and replace the file. Both packages use the same folders, so you can change from one to the other and keep Tally, its licence and the users.

## Print

Tally finds the printers of this computer by itself, with the default one already chosen. Nothing has to be set up in BooksAnywhere: if a printer works from other programs here, choose it in Tally's print settings. A printer you add later appears the next time you open Tally.

- The paper comes out at **this computer's** printer, whoever prints and wherever they are. To print somewhere else, export a PDF to `E:`, download it under **Files** and print it there.
- Everyone who signs in can use these printers. All their jobs carry the name `tally`.
- If the paper size is wrong, change the printer's default size in this computer's settings.
- No printer in Tally? Open <http://localhost:631/printers> on this computer. If it isn't listed there, add it in the system's printer settings first.

## Where things are

| Folder | Contents |
| --- | --- |
| `~/BooksAnywhere` | Your company data (T:), exports (E:) and Tally's setup files (I:), unless you chose others. |
| `~/.local/share/BooksAnywhere-server` | The server. `home` in it has Tally, its licence and the users. |
| `~/.local/share/com.ecombites.booksanywhere` | The app's settings and `server.log`. |

## Update or remove

Ask everyone to quit Tally first, then quit the app. To update, install the newer `.deb` the same way. Tally, its licence and the users stay.

```sh
sudo apt remove books-anywhere
```

This keeps the folders above. Surrender the licence in Tally before you delete `BooksAnywhere-server`.

## Good to know

- People who sign in can reach the three chosen folders, not the rest of the computer.
- Ubuntu 24.04 lets only named programs create sandboxes. The package adds an AppArmor profile for this app, `/etc/apparmor.d/booksanywhere`, and removes it again with the app.
- Tally ties its licence to the machine. Activation in this app hasn't been tested yet.

## What has been tested

On Ubuntu 24.04, with the program from the package: setup, a port that is taken, users, starting in the background, a crash, quitting, and replacing an old server without losing Tally. A stand-in for Tally passes the two-person browser test. The AppImage passed the same browser test there, with setup, a port that is taken, links, starting in the background, a second start, a crash and quitting.

Printing: a small Windows program in this server found the printers of a private CUPS, also ones added later, and its page reached a pretend printer correctly.

Not yet tested: the AppImage on other Linux systems, access from anywhere, licence activation, and a real printer. The real TallyPrime 7.2.1 (Edit Log) installs and opens in the installed `.deb`.
