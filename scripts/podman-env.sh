# shellcheck shell=bash
# Source this file. It sets a stable, project-private podman environment for mirage-lens.
# Rules (blueprint A4.2): own store under /workspace/mirage-lens-podman, own runtime dir, cgroupfs,
# file events. Never touch the stores of other loops. Never run podman reset.
_repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PODMAN_HOME=/workspace/mirage-lens-podman
mkdir -p "$PODMAN_HOME/run" "$PODMAN_HOME/storage" && chmod 700 "$PODMAN_HOME/run"
export XDG_RUNTIME_DIR="$PODMAN_HOME/run"
install -D -m 644 "$_repo/.sandcastle/podman-storage.conf" "$PODMAN_HOME/storage.conf"
export CONTAINERS_STORAGE_CONF="$PODMAN_HOME/storage.conf"
printf '[engine]\ncgroup_manager = "cgroupfs"\nevents_logger = "file"\n' >"$PODMAN_HOME/containers.conf"
export CONTAINERS_CONF="$PODMAN_HOME/containers.conf"
unset DBUS_SESSION_BUS_ADDRESS
# Preflight: refuse a desktop-session path.
if [[ "$XDG_RUNTIME_DIR$CONTAINERS_STORAGE_CONF" == */run/user/* ]]; then
  echo "podman-env: a path points at a desktop session" >&2
  # shellcheck disable=SC2317
  return 1 2>/dev/null || exit 1
fi
unset _repo
