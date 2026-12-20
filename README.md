# mirage-lens

[![CI](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml/badge.svg)](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml)
![Rust 2024](https://img.shields.io/badge/Rust-2024%20edition-dea584)
![License: MIT](https://img.shields.io/badge/license-MIT-blue)

mirage-lens is a live desktop viewer for the [Mirage](https://huggingface.co/Cactus-Compute/Mirage) vision model. It reads an RTSP video stream, runs Mirage on the newest frame through the Cactus engine, and draws boxes, masks, points, OCR text, relations, reasoning, and form answers over the video.

Use it to inspect model behavior in real time. It sends no alerts and saves no video. The desktop viewer targets macOS on Apple silicon (`arm64`). The core crates also build and test on Linux.

## Key features

- **Smooth live video:** A decode thread feeds a size-1 newest-wins slot so the UI never waits for model inference.
- **Interactive task controls:** The `egui` side panel offers `Fast`, `Objects`, and `Full` presets, section and field selectors, mask format options, and per-layer draw toggles.
- **Explicit freshness feedback:** The status bar shows result age, inference time, dropped frames, and video frame rate. Overlays fade after 1 s and clear after 2 s.
- **Zero-hardware demo mode:** `--demo` generates 25 fps video and replays 13 recorded Mirage outputs with no camera and no model weights.
- **Strict privacy and read-only camera access:** Credentials stay in git-ignored `lens.local.toml` (`chmod 600`). Telemetry is off (`CACTUS_TELEMETRY=0`, `DO_NOT_TRACK=1`). The app sends no write methods or request bodies and stops after 2 failed logins.
- **Hard Rust quality gates:** Workspace lints forbid `unsafe` code, enable `clippy::pedantic`, and enforce CRAP < 6 on every function in CI.

## Quick start

### Try demo mode (macOS Apple silicon)

Demo mode needs no camera, no engine files, and no model weights:

```sh
cargo run --release -p lens-viewer -- --demo
```

### Run with a live RTSP camera

1. Copy the example config and restrict file permissions:

   ```sh
   cp lens.example.toml lens.local.toml
   chmod 600 lens.local.toml
   ```

   Set `camera.url` (and `camera.username` / `camera.password` if required). Never commit `lens.local.toml`.

2. Download the Cactus engine files (the script verifies every SHA-256 hash):

   ```sh
   scripts/fetch-engine.sh --dest ~/.cache/mirage-lens/engine
   ```

3. Start the viewer (disables telemetry and verifies engine files):

   ```sh
   scripts/run.sh
   ```

   Use `scripts/run.sh --config PATH` for another config file, or `mirage-lens probe-rtsp` to test one login and print the stream codec and size.

### Task controls

| Control | What Mirage does |
| --- | --- |
| Preset `Fast` | Scene description only. |
| Preset `Objects` | Objects with boxes and scores. |
| Preset `Full` | All sections and all fields. |
| Sections | `scene`, `objects`, `regions`, `text`, `relations`, `events`, `reasoning`. |
| Fields | `bbox`, `score`, `mask`, `point`, `position`, `description`, `count`. |
| Mask format | Engine default, largest polygon, merged polygon, all polygons, bitmap. |
| Draw toggles | Show or hide boxes, masks, points, text lines, relations, reasoning, scene notes, and form answers. |

### Local checks

```sh
scripts/precommit.sh
```

Requires Rust via `rustup` (pinned in `rust-toolchain.toml`), `jq`, `cargo-llvm-cov@0.9.4`, and `cargo-crap@0.11.0`.

## How it was built

mirage-lens was built as a multi-crate Rust workspace with strict boundary separation between pure logic and platform code:

1. **Five-job CI gate first (PR #20):** Configured `fmt`, `clippy`, `test`, `crap` (< 6 per function), and `linux-core` (including `scripts/crap-selftest.sh`) before adding feature crates.
2. **Pure core and async pipeline on Linux (PRs #21–#28):** Implemented `lens-core` (task/form builders, typed Mirage output parser, overlay geometry and fade rules, secret-safe config) and `lens-pipeline` (`FrameSource` and `Inferer` traits, fakes, newest-wins slot, inference worker, and result mailbox) so every rule tests without a camera or GPU.
3. **Headless UI, engine adapter, and RTSP (PRs #30–#38):** Added `lens-app` (state, task panel, overlay painter with headless tests), `lens-cactus` (Cactus adapter + checksum-verified fetch script), `lens-rtsp` (`retina` + `openh264` decoder and pure helpers), `lens-viewer` (`eframe` macOS window), and `lens-cli` (`bench`, `probe-rtsp`).
4. **Demo mode and live wiring (PRs #41–#44):** Delivered `--demo` with end-to-end fake tests, then connected live RTSP to the viewer window with a two-try login cap and read-only keepalive rule.

```mermaid
flowchart LR
  CAM["RTSP camera (lens-rtsp)"] --> DEC["Decode thread"]
  DEC --> SLOT["Latest&lt;Frame&gt; slot (size 1, newest wins)"]
  SLOT --> INF["Inference thread (Mirage / Cactus)"]
  INF --> MBOX["Result mailbox (size 1)"]
  DEC --> UI["UI thread (egui / eframe)"]
  MBOX --> UI
  UI --> OUT["Live video + fading overlay + status bar"]
```

## Documentation

- [Architecture overview](docs/overview.md)
- [ADR 0001: Architecture](docs/adr/0001-architecture.md)
- [Product requirements (PRD)](docs/PRD.md)
- [Coding standards](docs/CODING_STANDARDS.md)
- [Glossary](GLOSSARY.md)
- [License (MIT)](LICENSE)
