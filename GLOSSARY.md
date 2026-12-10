# Glossary

| Term | Meaning |
|---|---|
| Mirage | A 51.3 M parameter vision model from Cactus Compute. File `mirage.cact` (21.6 MB). Apache-2.0. |
| Cactus engine | The C library that runs Mirage on the CPU (NEON on Apple silicon). Not thread-safe. |
| `cactus-rs`, `cactus-sys` | Unofficial Rust crates (0.3.0) for the Cactus engine. `cactus-sys` holds the FFI. |
| Task | One choice of Mirage output: for example scene, objects, masks, OCR. You choose it with an options JSON. |
| Options JSON | The JSON that selects `sections`, `fields`, thresholds and `mask_format` for one call. Mirage has no free-text prompt. |
| Section | A top-level part of the output: `scene`, `objects`, `regions`, `text`, `relations`, `events`, `reasoning`. |
| Field | A per-object value: `bbox`, `score`, `mask`, `point`, `position`, `description`, `count`. |
| Form | A structured question with a typed answer (choice, count, string or box) and probabilities. |
| Overlay | The drawing on top of the video: boxes, masks, points, text, relations. |
| Result age | Time from the end of an inference run to now. The overlay fades with it. |
| Inference time | Time that one Mirage call takes. |
| Newest-wins channel | A channel with one slot. A new frame replaces the old frame. |
| Frame | One decoded video picture (RGB bytes, width, height, capture time). |
| Source | The part that makes frames (`FrameSource`): the RTSP client or a fake. |
| Inferer | The trait that runs Mirage on a frame (`Inferer`): the real engine or a fake. |
| RTSP | Real Time Streaming Protocol. The way that IP cameras send live video. |
| Main stream, sub stream | Two streams of one camera. The main stream has the full resolution. The sub stream is smaller. |
| NEON | The ARM vector instruction set. The Cactus engine uses it on Apple silicon. |
| RLE | Run-length encoding. Mirage bitmap masks use it. |
| OCR | Optical character recognition: reading text in the picture. |
| CC | Cyclomatic complexity of a function. |
| CRAP | Change Risk Anti-Patterns score: CC squared times (1 minus coverage) cubed, plus CC. The gate needs every function below 6. |
| GATE=github | The merge gate is GitHub Actions plus branch protection on `main`. |
| Sandcastle | The loop (`@ai-hero/sandcastle`) that implements the issues in Podman containers. |
| Probe | A manual test on the real Mac or the real camera. Label `hardware`. |
