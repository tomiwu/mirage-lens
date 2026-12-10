# mirage-lens

[![ci](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml/badge.svg)](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml)

mirage-lens is a live viewer for the [Mirage](https://huggingface.co/Cactus-Compute/Mirage) vision model.
It reads a CCTV video stream (RTSP). It runs Mirage on the newest frame. It draws everything that the model returns on top of the video: boxes, masks, points, OCR text, relations, reasoning and form answers.

Use it to watch what the model does. It makes no alerts. It saves no video.

- Repository: public. Licence: MIT (see `LICENSE`).
- Language: Rust (stable 1.100, edition 2024). GUI: `egui` and `eframe` 0.38. Model engine: Cactus (`cactus-rs` 0.3.0).
- Target: MacBook Air M1, macOS arm64. The core crates also build and test on Linux.
- Status: under construction. The plan is in `docs/PRD.md`. The issues are in the issue tracker.

## How it works

```
RTSP camera -> decode thread -> [newest frame wins, size 1] -> inference thread (Mirage) -> last result
                      \                                                                     |
                       +--------------------> UI thread: newest frame + last result + age <--+
```

The UI never waits for the model. The overlay shows the age of the result and fades after 1 s.
See `docs/overview.md` and `docs/adr/0001-architecture.md`.

## Privacy

- The RTSP URL and the credentials stay in a local file (`lens.local.toml`). Git ignores it.
- The repository has no real IP address, no credential and no camera image.
- Telemetry is off (`CACTUS_TELEMETRY=0`, `DO_NOT_TRACK=1`).
- The camera is read-only. The app stops after 2 failed logins.

## Develop

```
scripts/precommit.sh    # fmt, clippy, test, coverage, CRAP (every function below 6)
```

You need Rust through `rustup` (the file `rust-toolchain.toml` selects it), `jq`, `cargo-llvm-cov` 0.9.4 and `cargo-crap` 0.11.0:

```
cargo install --locked cargo-llvm-cov@0.9.4 cargo-crap@0.11.0
```

## Gates

CI has five jobs. All five must pass before a merge to `main`.

- `fmt` (macos-15): `cargo fmt --all --check`.
- `clippy` (macos-15): clippy with `-D warnings` on the whole workspace.
- `test` (macos-15): `cargo test` on the whole workspace.
- `crap` (macos-15): coverage, then CRAP below 6 for every function.
- `linux-core` (ubuntu-latest): `scripts/precommit.sh` for the core crates, then `scripts/crap-selftest.sh`.

`scripts/crap-selftest.sh` proves that the CRAP gate fails on a function with CC 2 and no test.

CI never needs a camera or the model weights. Read `CLAUDE.md` and `docs/CODING_STANDARDS.md` before you change code.
