#!/bin/sh
# Always run as "tally", also from `docker compose exec`, which starts as root.
export HOME=/home/tally USER=tally
if [ "$(id -u)" = 0 ]; then
  exec setpriv --reuid tally --regid tally --init-groups python3 -m anywhere "$@"
fi
exec python3 -m anywhere "$@"
