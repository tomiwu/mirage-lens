# mirage-lens

[![ci](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml/badge.svg)](https://github.com/tomiwu/mirage-lens/actions/workflows/ci.yml)

mirage-lens is a live viewer for the [Mirage](https://huggingface.co/Cactus-Compute/Mirage) vision model.
It reads a CCTV video stream (RTSP). It runs Mirage on the newest frame. It draws everything that the model returns on top of the video: boxes, masks, points, OCR text, relations, reasoning and form answers.

Use it to watch what the model does. It makes no alerts. It saves no video.

- Repository: public. Licence: MIT (see `LICENSE`).
- Language: Rust (stable 1.100, edition 2024). GUI: `egui` and `eframe` 0.38. Model engine: Cactus (`cactus-rs` 0.3.0).
- Target: MacBook Air M1, macOS arm64. The core crates also build and test on Linux.
- Status: under construction. The plan is in `docs/PRD.md`. The issues are in the issue tracker.

## Quick start

Use the demo mode to try the app. It needs no camera, no engine and no model weights.

```
cargo run --release -p lens-viewer -- --demo
```

The demo shows a generated video (a moving bar, 25 frames a second). A fake model puts recorded Mirage outputs on top of it. Each fake run takes about 150 ms. You can click in the side panel, but the fake model does not read the options. It replays the same 13 recorded outputs in a loop.

The app supports macOS on Apple silicon only. On Linux, only the core crates build and test.

## Run with a camera

1. Copy the example config and edit your copy. Git ignores `lens.local.toml`.

   ```
   cp lens.example.toml lens.local.toml
   chmod 600 lens.local.toml
   ```

   Set `camera.url`. Set `camera.username` and `camera.password` if the camera needs a login. Never commit this file.

2. Fetch the engine and the model weights. The script checks each SHA-256.

   ```
   scripts/fetch-engine.sh --dest ~/.cache/mirage-lens/engine
   ```

3. Run the app. The script turns telemetry off and checks that the engine files exist.

   ```
   scripts/run.sh
   ```

   Use `scripts/run.sh --config PATH` for another config file.

Status: `scripts/run.sh` opens the window with the live camera. The window opens at once. The app connects to the camera in the background. A source error shows in the status line, for example a rejected login after 2 tries or an unsupported codec. The window stays open. Close it to stop the app. The app never tries a rejected login again in a loop. `mirage-lens probe-rtsp` makes one login try and prints the codec and the size of the stream.

## Tasks

The side panel builds the task for Mirage. A change applies to the next model run.

| Control | What Mirage does |
|---|---|
| Preset `Fast` | Scene description only. |
| Preset `Objects` | Objects with boxes and scores. |
| Preset `Full` | All sections and all fields. |
| Sections | `scene`, `objects`, `regions`, `text`, `relations`, `events`, `reasoning`. |
| Fields | `bbox`, `score`, `mask`, `point`, `position`, `description`, `count`. |
| Mask format | Engine default, largest polygon, merged polygon, all polygons, bitmap. |
| Draw toggles | Show or hide boxes, masks, points, text lines, relations, reasoning, scene notes and form answers. |

Mirage does not answer free text questions. It reads Latin letters only. Its scores are not calibrated. The overlay shows the output as it is. The status line shows the age of the result, the inference time, the number of dropped frames and the video frame rate. The overlay starts to fade when the result is 1 s old. It is gone when the result is 2 s old.

## Troubleshooting

- **The login fails.** The app makes at most 2 login tries. Then it stops and shows the error. It never tries again in a loop. Check the user name and the password in `lens.local.toml`. Then start the app again.
- **The engine is missing.** `scripts/run.sh` names the missing file and tells you to run `scripts/fetch-engine.sh`. A plain `cargo run` build has no engine. It prints "built without the engine feature". Use `scripts/run.sh`.
- **The app says that telemetry is on.** The engine must not send telemetry. Set both variables before you start the app: `CACTUS_TELEMETRY=0` and `DO_NOT_TRACK=1`. `scripts/run.sh` sets them for you.
- **The app warns about the mode of the config file.** Other users can read the file. Run `chmod 600 lens.local.toml`.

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
- The camera is read-only. The app sends no write method and no request body. A keepalive with no body is allowed. The app stops after 2 failed logins.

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

The job `build` (macos-15) is not required. It builds `mirage-lens` in release mode and uploads it as the artifact `mirage-lens-macos-arm64`.

`scripts/crap-selftest.sh` proves that the CRAP gate fails on a function with CC 2 and no test.

CI never needs a camera or the model weights. Read `CLAUDE.md` and `docs/CODING_STANDARDS.md` before you change code.
