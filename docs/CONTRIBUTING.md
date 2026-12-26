# Contributing

Reports from real Tally use are the most valuable thing right now: the Tally version, licence type, what worked and what didn't. Leave out serial numbers and company data.

```sh
python3 -m venv .venv && .venv/bin/pip install -e '.[dev]'
.venv/bin/ruff check . && .venv/bin/ruff format --check .
.venv/bin/pytest
```

The browser test needs Docker, `gcc-mingw-w64-x86-64` and Playwright. It **erases** its own separate test containers and folders, not yours:

```sh
pip install playwright && playwright install chromium
tests/e2e/run.sh
```

Never commit Tally's installer, a licence file or company data. We don't accept changes that get around licensing.

By contributing you agree that your work is published under the same licence, AGPL-3.0-or-later.
