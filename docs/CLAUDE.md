# BooksAnywhere: notes for Claude

Lets people use their own licensed Tally in any browser. A desktop app (Tauri; WSL on Windows, a bubblewrap sandbox on Linux) and a Docker version run the same Python server and Wine.

Read first: [development.md](development.md) (layout, checks, release, rules learned the hard way), [how-it-works.md](how-it-works.md), and the guides [windows.md](windows.md), [linux-app.md](linux-app.md) and [linux.md](linux.md) (Docker).

## Always

- The product is **BooksAnywhere** (`booksanywhere` in file names). Never put "Tally" in its name or logo. Say "works with TallyPrime", and keep the "not affiliated with Tally Solutions" note.
- Never add Tally's installer, licence files or company data, and nothing that gets around licensing. The default stays at 1 session.
- The licence is AGPL-3.0-or-later. New dependencies must be compatible with it.
- Don't install Wine or other packages on the developer's computer. Try things in a sandbox or container.
- The owner runs every `sudo` command. Give the exact command and wait.
- Never commit secrets or private email addresses. The public contact is the one in the README.
- Before you push: `ruff check .`, `ruff format --check .` and `pytest`. After changes to sessions or the browser pages, also the browser test.
- Say plainly what was tested, and what wasn't.
- Keep disk use low: only the two newest builds in `dist/`, and clear your own temporary files when a piece of work is finished.
- Whenever the version changes, [apps.ecombites.com](https://apps.ecombites.com/) has to be updated as well. A release isn't finished until that page shows the new version (see Download page below).
- Keep these documents up to date. All of them live in `docs/`, except the README.

## Other places

- Download page: the separate `ecombites-site` project. After a GitHub release, `./publish-booksanywhere.sh <version> "note"` there puts it on apps.ecombites.com. Only the newest version stays on that page.
- How-to video: `ecombites-videos/booksanywhere`.
