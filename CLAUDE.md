# CLAUDE.md: rules for coding agents in mirage-lens

Language: English, ASD-STE100 Simplified Technical English. Code, comments, commits, docs and issue comments. Short sentences. One idea per sentence.

## What this project is

A live desktop viewer for the Mirage vision model. RTSP video in, overlay of all model outputs out. Read `docs/PRD.md` (decisions, requirements, **Test decisions**), `docs/overview.md`, `docs/adr/0001-architecture.md` and `GLOSSARY.md`.

## Stack (exact versions; do not change them unless the issue says so)

- Rust stable 1.100.x (`rust-toolchain.toml` channel `1.100`), edition 2024, resolver 3.
- `eframe` / `egui` 0.38.0, `retina` 0.4.22, `openh264` 0.9.10, `cactus-rs` / `cactus-sys` 0.3.0.
- Tools: `cargo-llvm-cov` 0.9.4, `cargo-crap` 0.11.0, `jq`.
- There is no web search in the loop. When you need an API, read the crate source in `~/.cargo/registry/src/*/<crate>-<version>/`.

## Before each commit

Run `scripts/precommit.sh`. It runs fmt, clippy (`-D warnings`), test, coverage and CRAP. On Linux the scope is every crate except `lens-viewer`. Fix every failure. Copy the last lines of the real output into the commit message under `## Verification`.

## Hard rules

1. **CRAP below 6 for every function.** Keep CC at 4 or less. Test every branch. A function with CC 2 and no test scores 6.0 and fails. See `docs/CODING_STANDARDS.md`.
2. **No `skip if missing`** in scripts or CI. A missing tool is an error.
3. **Tests use fakes only.** No network, no camera, no model weights, no engine binary, no real time sleeps. See "Test decisions" in `docs/PRD.md`.
4. **No hotel data, no real IP address, no credential, no camera image** anywhere in the repository. Use `192.0.2.x` addresses and generated frames. Never print a secret.
5. **Only one thread calls the Cactus engine.** The UI thread never calls Mirage.
6. **The camera is read-only.** At most 2 login tries per device. Never loop on a rejected login.
7. **No `unsafe`** in the core crates (`unsafe_code = "forbid"` in the workspace lints). An issue can allow it in one named crate.
8. **Typed errors.** No `unwrap`, `expect`, `panic!`, `todo!`, `dbg!`, `println!` outside tests. Parsers return `Result`. The binary crate prints through one small output function.
9. **Pure logic in `lens-core`, `lens-pipeline`, `lens-app`.** Platform code stays thin (CC 1 per function) in `lens-rtsp`, `lens-cactus` and `lens-viewer`.
10. **Do the issue only.** One issue, one branch, one PR, at most about 500 changed lines. Do not edit `docs/PRD.md`, `.sandcastle/` or `.github/` unless the issue says so. If the PRD is wrong, write the fix with `gh issue comment`.
11. **Telemetry is off.** Set `CACTUS_TELEMETRY=0` and `DO_NOT_TRACK=1` before the engine loads.

## Commit message

`RALPH: #<issue> <short task>`, then the key decisions and files, then `## Verification` with the exact command and the real last lines of its output.

## Merge gate

GATE=github. The five required checks on `main` are `fmt`, `clippy`, `test`, `crap` (macos-15) and `linux-core` (ubuntu-latest). The loop squash-merges when all five succeed on the exact head commit. Nobody uses an admin override.
