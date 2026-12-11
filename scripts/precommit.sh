#!/usr/bin/env bash
# Run every gate of the project in the same order as CI. Run this before each commit.
# Scope: on macOS the whole workspace; on Linux every crate except lens-viewer (it needs the
# macOS GUI stack). Set LENS_SCOPE=all or LENS_SCOPE=core to override.
set -euo pipefail
cd "$(dirname "$0")/.."

CRAP_THRESHOLD="5.99" # a function passes only when its CRAP score is below 6

# A missing tool is an error. There is no "skip if missing".
for tool in cargo jq cargo-llvm-cov cargo-crap; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool" >&2; exit 1; }
done

scope="${LENS_SCOPE:-auto}"
if [ "$scope" = "auto" ]; then
  if [ "$(uname -s)" = "Darwin" ]; then scope=all; else scope=core; fi
fi

packages=()
while IFS= read -r name; do
  if [ "$scope" = "core" ] && [ "$name" = "lens-viewer" ]; then continue; fi
  packages+=("$name")
done < <(cargo metadata --no-deps --format-version 1 --locked | jq -r '.packages[].name' | sort)

cargo_p=()
for name in "${packages[@]}"; do cargo_p+=(-p "$name"); done

echo "== scope: $scope; packages: ${packages[*]}"
echo "== fmt"
cargo fmt --all --check
echo "== fetch-engine selftest"
scripts/fetch-engine-selftest.sh
echo "== clippy"
cargo clippy "${cargo_p[@]}" --all-targets --locked -- -D warnings
echo "== test"
cargo test "${cargo_p[@]}" --locked
echo "== coverage"
cargo llvm-cov "${cargo_p[@]}" --locked --lcov --output-path target/lcov.info
echo "== crap (every function below 6)"
cargo crap --lcov target/lcov.info "${cargo_p[@]}" --missing pessimistic \
  --fail-above --threshold "$CRAP_THRESHOLD"
echo "== all gates passed"
