#!/usr/bin/env bash
# Stop the mirage-lens loop and its whole process tree (tsx, node, sandcastle, containers).
# It touches only this project's pid file and this project's podman store.
set -uo pipefail
NAME=mirage-lens
DIR="$(cd "$(dirname "$0")/.." && pwd)"
PIDFILE=/workspace/${NAME}-state/${NAME}-loop.pid
if [ -f "$PIDFILE" ]; then
  pid="$(cat "$PIDFILE")"
  if kill -0 "$pid" 2>/dev/null; then
    pgid="$(ps -o pgid= -p "$pid" | tr -d ' ')"
    kill -TERM -- "-$pgid" 2>/dev/null || kill -TERM "$pid" 2>/dev/null
    sleep 3
    kill -KILL -- "-$pgid" 2>/dev/null || true
  fi
  rm -f "$PIDFILE"
fi
pkill -f "${DIR}/.sandcastle/node_modules/.bin/tsx .sandcastle/main.mts" 2>/dev/null || true
# shellcheck disable=SC1091
source "$DIR/scripts/podman-env.sh"
# Own store only: remove this project's containers.
podman ps -aq 2>/dev/null | xargs -r podman rm -f >/dev/null 2>&1 || true
echo "stopped"
