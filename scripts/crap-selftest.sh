#!/usr/bin/env bash
# Prove that the CRAP gate works. The gate must FAIL for a function with CC 2 and no test
# (score 6.0). It must PASS when only a fully tested function exists.
# The script builds a temporary crate with no dependencies, so it works offline.
set -euo pipefail

CRAP_THRESHOLD="5.99" # same value as scripts/precommit.sh and CI
root="$(cd "$(dirname "$0")/.." && pwd)"

# A missing tool is an error. There is no "skip if missing".
for tool in cargo cargo-llvm-cov cargo-crap; do
  command -v "$tool" >/dev/null || { echo "missing tool: $tool" >&2; exit 1; }
done

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Write the temporary crate for one variant: "with-untested" or "tested-only".
make_crate() {
  local variant="$1" dir="$work/$1"
  mkdir -p "$dir/src"
  cp "$root/rust-toolchain.toml" "$dir/rust-toolchain.toml"
  cat >"$dir/Cargo.toml" <<'TOML'
[package]
name = "crap-selftest"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]
TOML
  cat >"$dir/src/lib.rs" <<'RUST'
/// CC 2 and fully tested.
pub fn tested_clamp(x: i32) -> i32 {
    if x < 0 { 0 } else { x }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_negative_and_keeps_positive() {
        assert_eq!(tested_clamp(-1), 0);
        assert_eq!(tested_clamp(1), 1);
    }
}
RUST
  if [ "$variant" = "with-untested" ]; then
    cat >>"$dir/src/lib.rs" <<'RUST'

/// CC 2 and no test. Its CRAP score is 6.0.
pub fn untested_clamp(x: i32) -> i32 {
    if x < 0 { 0 } else { x }
}
RUST
  fi
}

# Run coverage and the CRAP gate on one variant. Return the exit code of the gate.
# "set -e" is off inside an "if" condition, so the commands are joined with "&&".
run_gate() {
  local variant="$1" log="$work/$1.log"
  make_crate "$variant"
  (
    cd "$work/$variant" \
      && export CARGO_TARGET_DIR="$work/target-$variant" \
      && cargo llvm-cov --offline --lcov --output-path lcov.info >"$log" 2>&1 \
      && cargo crap --lcov lcov.info --missing pessimistic --fail-above \
        --threshold "$CRAP_THRESHOLD" >>"$log" 2>&1
  )
}

failures=0

if run_gate with-untested; then
  echo "FAIL: the gate passed for a function with CC 2 and no test" >&2
  failures=$((failures + 1))
elif ! grep -q "✗.*untested_clamp" "$work/with-untested.log" \
  || ! grep -q "exceed CRAP threshold" "$work/with-untested.log"; then
  echo "FAIL: the gate failed, but not because of untested_clamp" >&2
  cat "$work/with-untested.log" >&2
  failures=$((failures + 1))
else
  echo "ok: the gate fails for a function with CC 2 and no test"
fi

if run_gate tested-only; then
  echo "ok: the gate passes when every function is tested"
else
  echo "FAIL: the gate failed for a crate with only a tested function" >&2
  cat "$work/tested-only.log" >&2
  failures=$((failures + 1))
fi

if [ "$failures" -ne 0 ]; then
  echo "crap-selftest: FAILED ($failures problem(s))" >&2
  exit 1
fi
echo "crap-selftest: PASSED"
