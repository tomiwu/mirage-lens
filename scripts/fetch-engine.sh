#!/usr/bin/env bash
# Fetch the Cactus engine files and the Mirage weights, and check each SHA-256.
# Usage: scripts/fetch-engine.sh [--base-url URL] [--dest DIR]
#   --base-url URL  take all three files from URL/<name> (default: the pinned Hugging Face URLs)
#   --dest DIR      write the files here (default: ~/.cache/mirage-lens)
# Checksums can be set for a test with LENS_SHA256_LIB, LENS_SHA256_HEADER, LENS_SHA256_WEIGHTS.
# The loop and CI never run this script against the network.
set -euo pipefail

ENGINE_URL="https://huggingface.co/Cactus-Compute/cactus/resolve/main/releases/4.2.2/macos-arm64"
WEIGHTS_URL="https://huggingface.co/Cactus-Compute/mirage/resolve/3d03cee88c0acbe4e71b94b567ab14e6e55f40c9"
SHA_LIB="${LENS_SHA256_LIB:-752bbc33ebe4ddf0028d0aaec20f006800c79f90e96248aa888017823f4870d5}"
SHA_HEADER="${LENS_SHA256_HEADER:-79d1afac0ae2945590b55253de71a69c4e8ac79bd4e7d5d53bafd4ece36bab1b}"
SHA_WEIGHTS="${LENS_SHA256_WEIGHTS:-4249a0f7515272ff76b9414bec17d7e7daf84b15b66c7fb4f17fce1e66f9f237}"

die() { echo "fetch-engine: $*" >&2; exit 1; }

base_url=""
dest="${HOME:?HOME is not set}/.cache/mirage-lens"
while [ $# -gt 0 ]; do
  case "$1" in
    --base-url) [ $# -ge 2 ] || die "--base-url needs a value"; base_url="$2"; shift 2 ;;
    --dest) [ $# -ge 2 ] || die "--dest needs a value"; dest="$2"; shift 2 ;;
    *) die "unknown argument: $1" ;;
  esac
done

# A missing tool is an error. There is no "skip if missing".
command -v curl >/dev/null || die "missing tool: curl"
if command -v shasum >/dev/null; then
  sha256() { shasum -a 256 "$1" | cut -d ' ' -f 1; }
elif command -v sha256sum >/dev/null; then
  sha256() { sha256sum "$1" | cut -d ' ' -f 1; }
else
  die "missing tool: shasum or sha256sum"
fi

mkdir -p "$dest"
# The export lines must hold absolute paths: the cactus-sys build script runs in another directory.
dest="$(cd "$dest" && pwd)"
tmp="$(mktemp -d "$dest/.fetch.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT

# fetch NAME URL SHA: skip when the file is good, else download, check and move into place.
fetch() {
  local name="$1" url="$2" want="$3" file="$dest/$1"
  if [ -f "$file" ] && [ "$(sha256 "$file")" = "$want" ]; then
    echo "ok (already there): $name"
    return 0
  fi
  echo "download: $name"
  curl --fail --silent --show-error --location --output "$tmp/$name" "$url" \
    || die "download failed: $name"
  local got
  got="$(sha256 "$tmp/$name")"
  [ "$got" = "$want" ] || die "checksum mismatch for $name: expected $want, got $got"
  mv "$tmp/$name" "$file"
  echo "ok: $name"
}

if [ -n "$base_url" ]; then
  lib_url="$base_url"; weights_url="$base_url"
else
  lib_url="$ENGINE_URL"; weights_url="$WEIGHTS_URL"
fi
fetch libcactus.a "$lib_url/libcactus.a" "$SHA_LIB"
fetch cactus.h "$lib_url/cactus.h" "$SHA_HEADER"
fetch mirage.cact "$weights_url/mirage.cact" "$SHA_WEIGHTS"

printf 'export CACTUS_LIB_DIR=%q\n' "$dest"
printf 'export LENS_WEIGHTS=%q\n' "$dest/mirage.cact"
