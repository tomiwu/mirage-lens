# ADR 0001: Architecture (Design A)

Status: accepted (2026-12-10). Owner can veto.

## Context

- Mirage runs in the Cactus engine. The engine has one process-global runtime. It is not thread-safe.
- Mirage needs 70-400 ms per call on an M1 (estimate). Video arrives at 25 frames per second.
- The user must see live video even when the model is slow.
- The viewer is for watching the model. It does not do alerts.

## Options

A. Pure Rust app: decode thread, newest-wins channel of size 1, one inference thread, egui UI.
B. Rust GUI with a Python sidecar (`cactus-compute` 4.3.1): two runtimes, more copying.
C. Small web viewer fed by a frame grabber: not Rust, video not smooth.

## Decision

Option A.

- Source thread -> `Latest<Frame>` slot (size 1, newest wins) -> inference thread -> result mailbox (size 1, newest wins) -> UI thread.
- The UI draws the newest frame and the last result. It shows the result age and the inference time. The overlay fades after 1 s.
- The inference thread owns the engine. No other thread calls it.
- The model and the camera sit behind traits (`Inferer`, `FrameSource`). Tests and demo mode use fakes.
- Crates split pure logic (Linux, tested) from platform code (`lens-viewer`, macOS).

## Consequences

- The overlay can lag behind the video. The status bar shows the lag.
- No queue grows. Frames that the model skips are dropped.
- `cactus-rs` is unofficial and pins engine 4.1.1. Engine 4.2.2 works through `CACTUS_LIB_DIR` (untested). The fallback is engine 4.1.1.
- If `cactus-rs` fails on the Mac, switch the `Inferer` implementation to a sidecar (Option B). The trait stays the same.
- H.265 needs another decoder (open item, issue #19).
