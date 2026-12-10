#!/usr/bin/env bash
# Build the loop image in the own podman store of this project. Check free disk first (about 6 GB).
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck disable=SC1091
source scripts/podman-env.sh
free_gb=$(df -BG --output=avail /workspace | tail -1 | tr -dc '0-9')
[ "$free_gb" -ge 10 ] || { echo "build-image: only ${free_gb} GB free on /workspace; need 10 GB" >&2; exit 1; }
podman build -t localhost/sandcastle:mirage-lens \
  --build-arg AGENT_UID="$(id -u)" --build-arg AGENT_GID="$(id -g)" \
  -f .sandcastle/Containerfile .sandcastle
podman run --rm --userns=keep-id --entrypoint sh localhost/sandcastle:mirage-lens \
  -c 'touch /tmp/smoke && node -v && cc --version | head -1 && nasm -v && jq --version && cargo --version && rustc --version && cargo clippy --version && rustfmt --version && cargo llvm-cov --version && cargo crap --version && claude --version && gh --version | head -1 && git --version'
