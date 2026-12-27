#!/usr/bin/env bash
# Publish dist/<version>/ as a GitHub release: scripts/github-release.sh <version>
set -euo pipefail
cd "$(dirname "$0")/.."
v="${1:?usage: $0 <version>}"
cd "dist/$v"
sha256sum -c --quiet SHA256SUMS.txt
gh release create "v$v" "booksanywhere_${v}_x64-setup.exe" "booksanywhere_${v}_amd64.deb" "booksanywhere_${v}_amd64.AppImage" SHA256SUMS.txt \
  --title "BooksAnywhere $v (beta)" \
  --notes "Beta: try it on a copy of your data first. Needs 64-bit Windows 10 (2004 or later) or 11, or Linux (the .deb for Ubuntu 24.04, Mint 22, Debian 12 or later; the AppImage for others), and your own Tally licence. On Windows, if SmartScreen warns, choose More info, then Run anyway."
