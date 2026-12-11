# mirage-lens: Product Requirements

Language: English, ASD-STE100 Simplified Technical English.
Status: approved by the owner ("Go for it", 2026-12-10). Repository: https://github.com/tomiwu/mirage-lens

## 1. Purpose

mirage-lens is a desktop app. It shows live CCTV video (RTSP). It runs the Mirage vision model on the video. It draws everything that Mirage returns on top of the picture.

The owner uses it to watch what the model does. He sees the boxes, the masks, the points, the text it reads (OCR), the relations, the reasoning text and the form answers. He can choose which tasks run.

The viewer does not make alerts. It does not store video. It is a window into the model.

## 2. Decisions (veto allowed)

The owner can veto each decision. A veto changes this file and the affected issues.

| Id | Decision | Reason |
|---|---|---|
| PS1 | Repository `tomiwu/mirage-lens`. | Short kebab-case name. |
| PS2 | Public, MIT licence. GATE=github. | The tool is generic. It holds no personal, family, hotel or payment data. |
| PS3 | Fine-grained PAT for this one repository only. Contents, Issues, Pull requests, Workflows, Administration and Actions, all read/write. The owner supplies it later in a masked field. | Blueprint rule. The loop needs it. |
| PS4 | Other secrets: the loop webhook URL and key, and the Claude Code token. | The loop needs them. They never enter the repository. |
| PS5 | Rust stable 1.100.x (`rust-toolchain.toml` channel `1.100`), edition 2024. `eframe` and `egui` 0.38.0. `retina` 0.4.22 for RTSP. `openh264` 0.9.10 for H.264 decoding. `cactus-rs` and `cactus-sys` 0.3.0 for the Mirage engine. | Newest stable versions on 2026-12-10. See section 7. |
| PS6 | CI on `macos-15` and one Linux job. Required jobs: `fmt`, `clippy`, `test`, `crap`, `linux-core`. `crap` uses `cargo-llvm-cov` 0.9.4 and `cargo-crap` 0.11.0. Every function must have CRAP below 6. No "skip if missing" step. CI uses fakes only. | Blueprint rule and owner instruction. |
| D1 | Target device: MacBook Air with M1 chip, macOS arm64. 8 GB RAM is assumed (not verified). | Owner fact. The probe issue checks it. |
| D2 | First live test: on the owner's camera network. The camera is read-only. The client sends no write method. It never sends `SET_PARAMETER` with a body. A keepalive with no body (`OPTIONS`, `GET_PARAMETER` or `SET_PARAMETER`) is allowed. At most 2 login tries per device. | Safety rule. `retina` 0.4.22 can send `SET_PARAMETER` with no body as a keepalive. |
| D3 | The RTSP URL and the credentials come from a local, git-ignored config file. The repository holds no real IP address, no credential, no hotel data and no camera image. Tests use invented data (`192.0.2.x`) and generated frames. | Public repository. |
| D4 | Design A (see `docs/adr/0001-architecture.md`): one decode thread, then a size-1 channel where the newest frame wins, then one inference thread. The UI draws the last result on the newest frame. It shows the result age and the inference time. The overlay fades after 1 s. | Cactus is not thread-safe. The UI must stay live when inference is slower than video. |
| D5 | The viewer draws every Mirage output: boxes, masks, points, OCR text with boxes, relations, reasoning, form answers. A side panel selects the tasks and fields. | Owner request. |
| D6 | Telemetry is off. `scripts/run.sh` sets `CACTUS_TELEMETRY=0` and `DO_NOT_TRACK=1`. The app refuses to load the engine when they are not set (the workspace forbids `unsafe`, and `set_var` is unsafe in edition 2024). | Privacy. |
| D7 | Engine: use the newest Cactus engine (release 4.2.2) through `CACTUS_LIB_DIR`. Fall back to the engine that `cactus-sys` 0.3.0 pins (4.1.1) when the newer engine fails. The weights file is the same for both (`mirage.cact`, SHA-256 `4249a0f7515272ff76b9414bec17d7e7daf84b15b66c7fb4f17fce1e66f9f237`). | The newer engine has better OCR. It is untested with `cactus-rs`. |
| D8 | H.264 is the first codec (`openh264` 0.9.10). H.265 is an OPEN ITEM. If the camera sends H.265, the fallback is VideoToolbox (crate `video-toolbox` 0.3.1) or GStreamer `vtdec` (crate `gstreamer` 0.25.4). The probe issue (#18) finds the codec. The conditional H.265 issue is #19. | The camera codec is unknown. |
| D9 | The loop runs on Linux. The core crates build and test on Linux. Code that needs macOS or the GUI stack sits in the crate `lens-viewer`, which the Linux scope skips. | The Sandcastle container is Linux. |
| D10 | `cactus-rs` licence: MIT OR Apache-2.0 (checked on crates.io, 2026-12-10). `cactus-sys` is the same. Mirage and the Cactus engine are Apache-2.0. | Legal check (A0.5). |
| D11 | The viewer is only for watching the model. It makes no alerts and sends nothing out. | Owner instruction. |
| D12 | Loop model fallback (blueprint v0.4). Claude Code stays the primary agent (`AGENT_PRIMARY=claude`, `CURSOR_FALLBACK=1`). On a Claude limit the loop uses the local Cursor CLI (`agent`, never cloud agents) in this order: `gemini-4-hydrogen-<effort>`, `gpt-6-luna-<effort>`, `claude-haiku-5-5-<effort>`, then the stronger set `gemini-4-neon-<effort>`, `gpt-6.1-sol-<effort>`, `claude-sonnet-5-5-<effort>`, `claude-opus-5-5-<effort>`. No `-fast` id. Never Composer 2.5 or Grok 4.7. During the fallback the reviewer is a different model than the author. The loop goes back to Claude Code when the reset time passes. If no fallback model can run, the loop pauses until the Claude reset. | Blueprint v0.4, Tomasz 2026-12-11. |

## 3. Scope

In scope:
- Read an RTSP stream (H.264 first).
- Show the live video in a window.
- Run Mirage tasks on the newest frame, on a separate thread.
- Draw all Mirage outputs on the video.
- Let the user pick tasks and fields in a side panel.
- Show timing: inference time and result age.
- A `bench` command (speed per task on image files) and a `probe-rtsp` command (codec and size of the stream).
- A demo mode that needs no camera and no model (fakes).

Out of scope:
- Alerts, notifications, any network output.
- Recording or saving video.
- Training or changing the model.
- Windows and Linux GUI builds. (Linux builds the core crates only.)
- Using the Neural Engine or the GPU. The engine runs on the CPU.

## 4. What Mirage returns

Mirage does not take free text. The app selects tasks with an options JSON.

- `sections`: `scene`, `objects`, `regions`, `text`, `relations`, `events`, `reasoning`.
- `fields` of an object: `bbox`, `score`, `mask`, `point`, `position`, `description`, `count`.
- Thresholds: `conf`, `text_conf`, `iou`, `mask_threshold`, `mask_tolerance`, `keyword_bias`.
- Limits: `max_objects`, `max_text_lines`, `max_tokens`. Flags: `nms`, `agnostic_nms`.
- `mask_format`: `largest`, `merged`, `polygons`, `bitmap` (run-length encoded).
- `language` (7 languages, includes Polish) and `keywords`.
- Forms: enum choice, bounded integer count, string, and box (`x-source`, `x-of`). Each answer has probabilities.
- Coordinates use a 0-1000 scale. Bitmap masks use image pixels.

Known limits: OCR reads Latin letters only. There is no free-form question answering. Scores are not calibrated. Output changes from frame to frame. Object ids are not unique (two objects can have id 1). Dark scenes are weak. Real examples: `crates/lens-core/tests/data/mirage_raw_outputs.json` (13 runs on a public sample image).

## 5. Requirements

R1. The app opens an RTSP stream from a local config file and shows live video.
R2. The video never freezes when inference is slow. The UI thread never calls Mirage.
R3. Only one thread calls the Cactus engine. All calls are serialised.
R4. The newest frame replaces the older frame in the channel. The channel has size 1.
R5. The overlay shows the last result on the newest frame. The status bar shows the result age (ms) and the inference time (ms). The overlay stays fully visible while the result age is 1000 ms or less. It then fades in a straight line and is gone at 2000 ms (both values are settings: `fade_after_ms` 1000, `fade_over_ms` 1000).
R6. The viewer draws: boxes with name and score; masks (polygons and bitmap); points; OCR text with its box; relations (lines between objects, with the predicate); reasoning text; scene attributes; form answers with probabilities.
R7. A side panel selects sections, fields, `mask_format`, thresholds and presets (Fast, Objects, Full). A change applies to the next inference run.
R8. A failed login stops after 2 tries. A lost stream reconnects with back-off. The app never retries a rejected login in a loop.
R9. The config file is git-ignored. Logs and the UI never show the password. `Debug` output of the config hides it.
R10. `bench` prints the time per task as JSON and as a table (also for a timed run, to see thermal throttle). `probe-rtsp` makes one login try, prints codec, size and frame rate, and exits.
R11. Demo mode runs the full pipeline with a generated video and a fake model. CI uses it.
R12. Telemetry is off in every run. The app refuses to load the engine unless `CACTUS_TELEMETRY=0` and `DO_NOT_TRACK=1` are set.

## 6. Lowest target device and resource budget

Lowest device: MacBook Air M1 (fanless, 4 performance and 4 efficiency cores), macOS arm64, 8 GB RAM assumed. The probe issue (#18) records `sysctl hw.model hw.memsize` and the real numbers.

Budget (targets, not yet measured):
- Memory: below 1.5 GB for the whole app. The model file is 21.6 MB.
- Video: 25 frames per second drawn at 1080p (sub stream or main stream) with no stall.
- Inference (estimate from published numbers, unmeasured on M1): full description 200-400 ms (2.5-5 per second). One-field form 70-110 ms. The probe issue replaces these with measured values.
- A 5-minute run on the fanless Air must not crash. The status bar shows the throttle through the inference time.

## 7. Facts checked on 2026-12-10

- Rust stable: 1.100.1. `retina` 0.4.22 needs Rust 1.96. `eframe` 0.38.0 needs Rust 1.95. `cactus-rs` 0.3.0 needs 1.85.
- `retina` 0.4.22 (MIT OR Apache-2.0): RTSP client, H.264/H.265/MJPEG depacketize, digest auth, TCP interleave. It does not decode.
- `openh264` 0.9.10 (BSD-2-Clause): H.264 decoder. The build from source needs a C++ compiler and `nasm`. Cisco's patent licence covers only Cisco's own binary.
- `eframe` and `egui` 0.38.0 (MIT OR Apache-2.0). Default renderer `wgpu` (Metal on macOS).
- `cactus-rs` and `cactus-sys` 0.3.0 (MIT OR Apache-2.0, unofficial). They pin engine 4.1.1. `CACTUS_LIB_DIR` points them at another engine build.
- Official engine 4.2.2 for macOS arm64: `libcactus.a` SHA-256 `752bbc33ebe4ddf0028d0aaec20f006800c79f90e96248aa888017823f4870d5`. The engine is CPU only (NEON). It has no Metal, Core ML or Neural Engine code. One process-global runtime: not thread-safe.
- Dahua RTSP URL form: `rtsp://USER:PASS@HOST:554/cam/realmonitor?channel=1&subtype=1` (`subtype=0` main stream, `1` sub stream).
- Tools: `cargo-llvm-cov` 0.9.4, `cargo-crap` 0.11.0 (`--threshold 5.99` makes a score of exactly 6.0 fail; checked).

## 8. Limits (A0.3)

- GitHub Actions on a public repository: standard runners, including `macos-15`, are free. Jobs run at most 6 hours.
- The loop box has about 23 GB free disk. The loop image is about 3-4 GB. One loop worker only (`LOOP_WORKERS=1`).
- The agent idle timeout is 600 s: the loop agent has no web search. Put versions in issue text.
- Hugging Face hosts the engine and the weights. No Hugging Face login is needed.
- The Claude Code limits (5-hour and weekly) can pause the loop.

## 9. Test decisions

Rules for every test in this repository.

1. Tests use no network, no camera, no model weights and no engine binary. CI never downloads weights.
2. The model and the camera sit behind traits (`Inferer`, `FrameSource`). Tests use fakes that live in the same crates (module `fakes`).
3. Test data: the file `crates/lens-core/tests/data/mirage_raw_outputs.json` holds real Mirage output for a public sample image (a stop sign). Parser and overlay tests read it. New fixtures are small JSON files or generated frames (gradients, checkerboards). A fixture never holds a photo, a real IP address, a credential or hotel data. Addresses use the `192.0.2.0/24` range.
4. Time is injected (a `Clock` trait). No test calls `sleep` to wait for another thread. Threads are joined, and channel receives use a timeout of 5 s.
5. UI logic runs headless: `egui::Context::run` with a `RawInput`. Painting is tested by inspecting the shapes that the painter produced.
6. Parsers are tested with the real fixture, with each field missing, and with bad input. A parser returns a typed error. It never panics.
7. Every function has CRAP below 6. Keep cyclomatic complexity (CC) at 4 or less. Test every branch. At 100% line coverage the CRAP score equals the CC. A function with CC 2 and no test scores 6.0 and fails.
8. Thin adapters (RTSP network code, Cactus FFI call, eframe `main`) hold no logic. Each adapter function has CC 1. Logic goes into pure functions that tests cover.
9. Code behind the cargo feature `engine` (real Cactus) and the `lens-viewer` crate is not built by the Linux scope. macOS CI builds `lens-viewer` without the `engine` feature. The probe issue (#18) checks the engine on the real Mac.
10. Each issue keeps its tests in the same PR. The loop runs `scripts/precommit.sh` before each commit.

## 10. Check list per gate

| Gate | Where | What |
|---|---|---|
| `fmt` | macos-15 | `cargo fmt --all --check` |
| `clippy` | macos-15 | `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| `test` | macos-15 | `cargo test --workspace --locked` |
| `crap` | macos-15 | `cargo llvm-cov` then `cargo crap` with threshold 5.99 over the whole workspace |
| `linux-core` | ubuntu-latest | the same four steps, for every crate except `lens-viewer` |
| local (loop, Linux) | Sandcastle container | `scripts/precommit.sh` (scope `core`) |
| local (Mac) | the owner's Mac | `scripts/precommit.sh` (scope `all`) |

## 11. Open items

- O1. Camera codec: H.264 or H.265. The probe issue #18 decides. Issue #19 (H.265) waits for it.
- O2. Engine 4.2.2 with `cactus-rs` 0.3.0 is untested. The probe issue #18 tests it. The fallback is engine 4.1.1.
- O3. M1 speed is unmeasured. Section 6 holds estimates only.
- O4. Real RAM of the Mac (8 GB assumed).
- O5. The route from the Mac to the camera (LAN or VPN). The owner decides.
- O6. Mirage is a general scene model, not a person detector. The viewer shows its output as it is.

## 12. Issues

Only issues with the label `Sandcastle` go to the loop. Issues with `hardware` or `needs-validation` need Tomasz or a bot with access to his Mac.

| # | Title | Labels | Blocked by |
|---|---|---|---|
| 1 | PRD (this file) | - | - |
| 2 | CI: GitHub Actions jobs fmt, clippy, test, crap, linux-core | Sandcastle, priority: critical | - |
| 3 | Branch protection on main (required checks fmt, clippy, test, crap, linux-core) | needs-validation, priority: critical | #2 |
| 4 | lens-core: Mirage task options builder and form builder | Sandcastle, priority: high | #2 |
| 5 | lens-core: typed Mirage output and parser | Sandcastle, priority: high | #4 |
| 6 | lens-core: overlay model (pure geometry, colours, fade) | Sandcastle, priority: high | #5 |
| 7 | lens-core: local config file with secret-safe types | Sandcastle, priority: medium | #2 |
| 8 | lens-pipeline: Frame, newest-wins slot, clock, FrameSource and fake | Sandcastle, priority: high | #2 |
| 9 | lens-pipeline: Inferer trait, fake, inference worker, result mailbox, stats | Sandcastle, priority: high | #4, #5, #8 |
| 10 | lens-cactus: Cactus engine adapter (feature engine) and fetch script | Sandcastle, priority: medium | #9 |
| 11 | lens-rtsp: pure helpers (retry policy, Annex B, YUV to RGB, stream info) | Sandcastle, priority: medium | #7, #8 |
| 12 | lens-rtsp: RtspSource (retina + openh264) and probe | Sandcastle, priority: medium | #11 |
| 13 | lens-app: app state and task panel (egui, headless tests) | Sandcastle, priority: high | #4, #9 |
| 14 | lens-app: overlay painter and status bar | Sandcastle, priority: high | #6, #13 |
| 15 | lens-viewer: eframe window, wiring of threads, run script (macOS) | Sandcastle, priority: high | #7, #9, #12, #14 |
| 16 | lens-cli: bench and probe-rtsp subcommands | Sandcastle, priority: medium | #10, #12, #15 |
| 17 | Demo mode, end-to-end test with fakes, README usage | Sandcastle, priority: medium | #15 |
| 18 | Probe on the real Mac and camera: M1 speed, engine 4.2.2, codec, live run | hardware, needs-validation, priority: high | #16, #17 |
| 19 | H.265 decoder (only if the camera sends H.265) | needs-validation, priority: medium | #18 |

Order of work: #2 (CI) first. Then #3 (branch protection, after the PAT exists and #2 ran once). Then the code issues by priority and by the `Blocked by` lines.
