#!/usr/bin/env bash
# Test scripts/fetch-engine.sh with a file:// base URL. It uses no network.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
fetch="$here/fetch-engine.sh"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src="$work/src"
mkdir -p "$src"
printf 'lib' >"$src/libcactus.a"
printf 'header' >"$src/cactus.h"
printf 'weights' >"$src/mirage.cact"

sum() { if command -v shasum >/dev/null; then shasum -a 256 "$1"; else sha256sum "$1"; fi | cut -d ' ' -f 1; }
export LENS_SHA256_LIB="$(sum "$src/libcactus.a")"
export LENS_SHA256_HEADER="$(sum "$src/cactus.h")"
export LENS_SHA256_WEIGHTS="$(sum "$src/mirage.cact")"

fail() { echo "selftest FAILED: $*" >&2; exit 1; }

# Good case: three files, checksums match, the export line is printed.
dest="$work/good"
out="$("$fetch" --base-url "file://$src" --dest "$dest")" || fail "good case exited non-zero"
for name in libcactus.a cactus.h mirage.cact; do
  [ -f "$dest/$name" ] || fail "good case: $name is missing"
done
echo "$out" | grep -qx "export CACTUS_LIB_DIR=$dest" || fail "good case: no export line"

# Relative case: a relative --dest gives absolute export lines.
out="$(cd "$work" && "$fetch" --base-url "file://$src" --dest rel)" || fail "relative case exited non-zero"
echo "$out" | grep -qx "export CACTUS_LIB_DIR=$work/rel" || fail "relative case: export line is not absolute"

# Skip case: the checksum matches, so the script does not need the source.
rm -rf "$src.gone"; mv "$src" "$src.gone"
out="$("$fetch" --base-url "file://$src" --dest "$dest")" || fail "skip case exited non-zero"
echo "$out" | grep -q "already there" || fail "skip case: no skip message"
mv "$src.gone" "$src"

# Mismatch case: the file is wrong, the script fails and keeps no bad file.
dest="$work/mismatch"
if LENS_SHA256_HEADER="$(printf x | sum /dev/stdin)" "$fetch" --base-url "file://$src" --dest "$dest" 2>"$work/err"; then
  fail "mismatch case exited zero"
fi
grep -q "checksum mismatch for cactus.h" "$work/err" || fail "mismatch case: no clear message"
[ ! -e "$dest/cactus.h" ] || fail "mismatch case: bad file was kept"

# Missing file case: the source has no weights, so the download fails.
dest="$work/missing"
rm "$src/mirage.cact"
if "$fetch" --base-url "file://$src" --dest "$dest" 2>"$work/err"; then
  fail "missing case exited zero"
fi
grep -q "download failed: mirage.cact" "$work/err" || fail "missing case: no clear message"

# A bad option is an error.
if "$fetch" --nope 2>/dev/null; then fail "bad option exited zero"; fi

echo "fetch-engine selftest: ok"
