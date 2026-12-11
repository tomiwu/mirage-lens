#!/usr/bin/env bash
# Start the Sandcastle loop of mirage-lens one time. Safe to call many times at the same moment.
# State (the loop-health routine reads these paths; they survive a box restore, unlike /tmp):
#   pid     /workspace/mirage-lens-state/mirage-lens-loop.pid
#   status  /workspace/mirage-lens-state/mirage-lens-loop.status.json   (field last_progress_at)
#   log     /workspace/mirage-lens-state/mirage-lens-loop.log           (own log, appended)
# Secrets: .sandcastle/.env (PAT, Claude token; gitignored). Webhook values stay OUTSIDE that file:
#   /workspace/mirage-lens-secrets/loop-webhook.env (LOOP_WEBHOOK_URL, LOOP_WEBHOOK_KEY; mode 600).
set -euo pipefail
NAME=mirage-lens
DIR="$(cd "$(dirname "$0")/.." && pwd)"
STATE=/workspace/${NAME}-state
mkdir -p "$STATE"
exec 9>"$STATE/${NAME}-loop.lock"
flock -n 9 || { echo "locked: another start is in progress"; exit 0; }
PIDFILE="$STATE/${NAME}-loop.pid"
if [ -f "$PIDFILE" ] && kill -0 "$(cat "$PIDFILE")" 2>/dev/null; then
  echo "running: pid $(cat "$PIDFILE")"; exit 0
fi
if pgrep -f "${DIR}/.sandcastle/node_modules/.bin/tsx .sandcastle/main.mts" >/dev/null; then
  echo "running: a loop process exists without a pid file"; exit 0
fi
# One worker only. A higher value needs a dated owner rule in .sandcastle/loop-policy.json.
if [ "${LOOP_WORKERS:-1}" != "1" ]; then
  grep -q '"ownerWorkersRule"' "$DIR/.sandcastle/loop-policy.json" \
    || { echo "LOOP_WORKERS=${LOOP_WORKERS} refused: no dated owner rule in .sandcastle/loop-policy.json" >&2; exit 1; }
fi
export LOOP_WORKERS=1
cd "$DIR"
# shellcheck disable=SC1091
source scripts/podman-env.sh
command -v podman >/dev/null || { echo "podman is missing" >&2; exit 1; }
# Preflight 1: the image exists and runs. Rebuild THIS project's image only.
LOOP_IMAGE=localhost/sandcastle:mirage-lens
if ! { podman image exists "$LOOP_IMAGE" &&
  podman run --rm --userns=keep-id --entrypoint sh "$LOOP_IMAGE" -c 'touch /tmp/smoke'; }; then
  echo "loop image is missing or does not run: building it (own store only)" >&2
  bash scripts/build-image.sh
fi
# Preflight 2: node_modules of the host process.
[ -x .sandcastle/node_modules/.bin/tsx ] || (cd .sandcastle && npm ci --no-audit --no-fund)
# The box GH_TOKEN may be invalid or read-only. Drop it, then load the project file (PAT, Claude token).
unset GH_TOKEN
[ -f .sandcastle/.env ] || { echo ".sandcastle/.env is missing" >&2; exit 1; }
set -a
# shellcheck disable=SC1091
source .sandcastle/.env
set +a
[ -n "${GH_TOKEN:-}" ] || { echo "GH_TOKEN is missing in .sandcastle/.env" >&2; exit 1; }
WEBHOOK_ENV="${WEBHOOK_ENV:-/workspace/${NAME}-secrets/loop-webhook.env}"
if [ -f "$WEBHOOK_ENV" ]; then
  set -a
  # shellcheck disable=SC1090
  source "$WEBHOOK_ENV"
  set +a
else
  echo "warning: $WEBHOOK_ENV is missing. Loop events are not sent." >&2
fi
# git push on the host uses the PAT through the gh credential helper.
git config --local credential.https://github.com.helper '!gh auth git-credential'
git config --local user.name >/dev/null 2>&1 || git config --local user.name "Tomasz Wu"
git config --local user.email >/dev/null 2>&1 || git config --local user.email "tomiwu@users.noreply.github.com"
export PROJECT="$NAME" GH_REPO="tomiwu/${NAME}" STATUS_FILE="$STATE/${NAME}-loop.status.json"
export AGENT_PRIMARY="${AGENT_PRIMARY:-claude}"
export CURSOR_FALLBACK="${CURSOR_FALLBACK:-1}"
LOG="$STATE/${NAME}-loop.log"
echo "=== start $(date -Is) ===" >>"$LOG"
setsid nohup bash -c "cd '$DIR' && exec '$DIR/.sandcastle/node_modules/.bin/tsx' .sandcastle/main.mts" >>"$LOG" 2>&1 9>&- &
echo $! >"$PIDFILE"
sleep 5
echo "started: pid $(cat "$PIDFILE") log $LOG"
