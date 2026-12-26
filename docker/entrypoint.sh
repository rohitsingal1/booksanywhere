#!/bin/sh
# Match the "tally" user to PUID/PGID so files in your folders belong to you, then drop root.
set -eu
PUID="${PUID:-1000}" PGID="${PGID:-1000}"
if [ "$PUID" = 0 ]; then
  echo "PUID can't be 0: Tally should not run as root." >&2
  exit 1
fi
groupmod -o -g "$PGID" tally
usermod -o -u "$PUID" tally 2>/dev/null
mkdir -p /home/tally/state
if [ "$(stat -c %u:%g /home/tally)" != "$PUID:$PGID" ] || [ "$(stat -c %u:%g /home/tally/state)" != "$PUID:$PGID" ]; then
  chown -R "$PUID:$PGID" /home/tally
fi
mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
for folder in /data /exports; do
  if ! setpriv --reuid tally --regid tally --init-groups test -w "$folder"; then
    echo "WARNING: $folder is not writable by $PUID:$PGID. Set PUID and PGID in .env, or fix the folder's owner." >&2
  fi
done
exec "$@"
