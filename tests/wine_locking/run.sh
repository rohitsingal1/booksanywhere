#!/bin/bash
# Shows why all sessions share one Wine prefix. Needs Docker and gcc-mingw-w64-x86-64.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 777 "$work"
for name in exclusive range; do x86_64-w64-mingw32-gcc "$here/$name.c" -o "$work/$name.exe"; done
docker run --rm -i -v "$work:/t" --user tally -e HOME=/home/tally --entrypoint bash anywhere-for-tally <<'IN'
export WINEDEBUG=-all
for p in a b; do WINEPREFIX=/home/tally/$p wineboot -i >/dev/null 2>&1; WINEPREFIX=/home/tally/$p wineserver -w; done
for test in exclusive range; do
  for second in b a; do
    [ $second = a ] && echo "== $test, one prefix" || echo "== $test, separate prefixes"
    rm -f /t/file
    WINEPREFIX=/home/tally/a wine "Z:\\t\\$test.exe" 'Z:\t\file' hold 2>/dev/null &
    sleep 6
    WINEPREFIX=/home/tally/$second wine "Z:\\t\\$test.exe" 'Z:\t\file' try 2>/dev/null
    wait
  done
done
IN
