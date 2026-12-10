# shellcheck shell=bash
# Source this file. It sets a stable, project-private podman environment for mirage-lens.
# Rules (blueprint A4.2): own store under /workspace/mirage-lens-podman, own runtime dir, cgroupfs,
# file events. Never touch the stores of other loops. Never run podman reset.
_repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PODMAN_HOME=/workspace/mirage-lens-podman
mkdir -p "$PODMAN_HOME/run" "$PODMAN_HOME/storage" && chmod 700 "$PODMAN_HOME/run"
export XDG_RUNTIME_DIR="$PODMAN_HOME/run"
# Write each config file only when its content changes, and replace it atomically. Another shell
# (or the running loop) can source this file at any time. A rewrite in place would remove the file
# for a moment, and a podman call in that moment fails with "stat storage.conf: no such file".
_put() { # _put <source-file> <dest>
  cmp -s "$1" "$2" 2>/dev/null && return 0
  cp "$1" "$2.new.$$" && chmod 644 "$2.new.$$" && mv -f "$2.new.$$" "$2"
}
_tmp_containers="$(mktemp)"
printf '[engine]\ncgroup_manager = "cgroupfs"\nevents_logger = "file"\n' >"$_tmp_containers"
_put "$_repo/.sandcastle/podman-storage.conf" "$PODMAN_HOME/storage.conf"
_put "$_tmp_containers" "$PODMAN_HOME/containers.conf"
rm -f "$_tmp_containers"
unset _tmp_containers
unset -f _put
export CONTAINERS_STORAGE_CONF="$PODMAN_HOME/storage.conf"
export CONTAINERS_CONF="$PODMAN_HOME/containers.conf"
unset DBUS_SESSION_BUS_ADDRESS
# Preflight: refuse a desktop-session path.
if [[ "$XDG_RUNTIME_DIR$CONTAINERS_STORAGE_CONF" == */run/user/* ]]; then
  echo "podman-env: a path points at a desktop session" >&2
  # shellcheck disable=SC2317
  return 1 2>/dev/null || exit 1
fi
unset _repo
