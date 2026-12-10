# Overview

## What the program does

1. The **source** connects to an RTSP camera and makes frames.
2. The **frame slot** keeps only the newest frame.
3. The **inference worker** takes the newest frame, runs Mirage with the chosen options, and parses the JSON into typed output.
4. The **UI** shows the newest frame at once. It draws the last typed output on top (the overlay) and shows its age and inference time.

## Crates

| Crate | Content | Builds on Linux |
|---|---|---|
| `lens-core` | Pure types: options builder, output parser, overlay model, config, time helpers | yes |
| `lens-pipeline` | Frame type, newest-wins slot, `FrameSource` and `Inferer` traits, worker threads, fakes | yes |
| `lens-rtsp` | RTSP source (`retina`) and H.264 decoder (`openh264`), stream probe | yes |
| `lens-cactus` | `Inferer` for the real engine (`cactus-rs`), feature `engine` | yes (feature off) |
| `lens-cli` | Command-line model: `bench` and `probe-rtsp` arguments, timing statistics, table output | yes |
| `lens-app` | egui app state, task panel, overlay painter, status bar. No window code. | yes |
| `lens-viewer` | The binary `mirage-lens`: eframe window, wiring, `bench` and `probe-rtsp` commands | no (macOS) |

## Threads

- Source thread: decodes video. It never waits for inference.
- Inference thread: the only thread that calls Cactus.
- UI thread: draws. It never calls Mirage.

## Data

- A `Frame` holds RGB bytes. The inference thread copies and scales the newest frame to the size Mirage needs.
- A `Detection` result holds the parsed output, the frame id, the start time, the inference time and the options that made it.
- Mirage coordinates use a 0-1000 scale. The overlay code converts them to pixels.

## Files that the owner keeps on the Mac

- `lens.local.toml`: camera URL, credentials, options. Git ignores it.
- The engine build (set `CACTUS_LIB_DIR`) and the weights `mirage.cact` (SHA-256 in the PRD).
