#!/usr/bin/env bash
# Run mirage-lens with the real engine.
# Usage: scripts/run.sh [--config FILE]
# The script runs from the repository root. A relative FILE starts from there, and so does the
# default ./lens.local.toml.
# The engine files come from CACTUS_LIB_DIR (default: ~/.cache/mirage-lens/engine).
# The weights come from LENS_WEIGHTS (default: mirage.cact in that directory).
# Get the files with: scripts/fetch-engine.sh --dest ~/.cache/mirage-lens/engine
set -euo pipefail
cd "$(dirname "$0")/.."

die() { echo "run: $*" >&2; exit 1; }

# Telemetry stays off. The app checks these two values before it loads the engine.
export CACTUS_TELEMETRY=0
export DO_NOT_TRACK=1

lib_dir="${CACTUS_LIB_DIR:-${HOME:?HOME is not set}/.cache/mirage-lens/engine}"
weights="${LENS_WEIGHTS:-$lib_dir/mirage.cact}"
hint="run scripts/fetch-engine.sh --dest \"$lib_dir\" first"

[ -f "$lib_dir/libcactus.a" ] || die "engine file missing: $lib_dir/libcactus.a ($hint)"
[ -f "$lib_dir/cactus.h" ] || die "engine file missing: $lib_dir/cactus.h ($hint)"
[ -f "$weights" ] || die "weights missing: $weights ($hint)"

export CACTUS_LIB_DIR="$lib_dir"
export LENS_WEIGHTS="$weights"

exec cargo run --release -p lens-viewer --features engine -- "$@"
