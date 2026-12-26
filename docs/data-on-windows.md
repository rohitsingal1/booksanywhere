# When the data is on a Windows PC

The safest layout is the reverse: keep the data on the computer that runs this project (`DATA_DIR`), and share that folder with the Windows PCs if they need it. Better still, let everyone use Tally through this project, so all sessions run in one place and file locks are fully honoured.

## Why a network share is riskier

Linux does not pass Windows' "exclusive access" requests on to a file server. If someone uses Tally on a Windows PC while someone else uses it here, on the same company, neither side may notice the other. Byte-range locks do go to the server, but whether that is enough for Tally hasn't been tested. This may also be behind crashes people see when they run Tally in Wine on a Samba folder.

If you use a share anyway:

- Don't open the same company from a Windows PC and from here at the same time.
- Use a wired network.
- Take a Tally backup first, and test on a copy.

## Set it up (Linux host)

Put the share's details in `.env`:

```sh
SMB_SHARE=//192.168.1.10/TallyData
SMB_USER=tally
SMB_PASSWORD=...
```

Then:

```sh
sudo apt install cifs-utils
docker compose -f compose.yml -f compose.windows-share.yml up -d
```

If you change these values later, run `docker compose down` and `docker volume rm anywhere-for-tally_share`. That removes only the connection, not your files.
