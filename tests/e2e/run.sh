#!/bin/bash
# Installs a stand-in for Tally through the web page and uses it as two people, one on a phone.
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
mkdir "$work/data" "$work/exports" "$work/installer"
export COMPOSE_PROJECT_NAME=anywhere-e2e COMPOSE_FILE=compose.yml COMPOSE_ENV_FILES=/dev/null
export PORT=18080 MAX_SESSIONS=2 DATA_DIR="$work/data" EXPORTS_DIR="$work/exports" INSTALLER_DIR="$work/installer"
PUID=$(stat -c %u "$work") PGID=$(stat -c %g "$work")
[ "$PUID" = 0 ] && PUID=1000 PGID=1000 && chown -R 1000:1000 "$work"
export PUID PGID
trap 'docker compose logs app | tail -20; docker compose down -v >/dev/null 2>&1; rm -rf "$work"' EXIT
x86_64-w64-mingw32-gcc -mwindows tests/e2e/fake_tally.c -o "$work/installer/setup.exe" -lgdi32
docker compose up -d app
echo 'owner-pass-1234' | docker compose exec -T app anywhere user add rohit --admin
echo 'staff-pass-1234' | docker compose exec -T app anywhere user add asha
python3 tests/e2e/flow.py "http://127.0.0.1:$PORT" "$EXPORTS_DIR" "${SHOTS:-$work}"
