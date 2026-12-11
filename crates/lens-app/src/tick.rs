//! One UI tick: take the newest frame and result, then draw the whole window.
//!
//! The UI thread calls `frame_tick` once for each repaint. It never blocks: it reads both slots
//! with a zero timeout. It sees the model only through `Latest<Detection>`, so it cannot call
//! the inferer.

use std::time::Duration;

use egui::{CentralPanel, Context, Panel, TextureHandle, Ui, Vec2};
use lens_pipeline::{Clock, Detection, Frame, Latest, Stats, Take};

use crate::status::status_line;
use crate::{PanelModel, RequestSink, show_task_panel, upload_frame, video_ui};

/// Time until the next repaint. The video stays live at about 30 repaints a second.
pub const REPAINT_AFTER: Duration = Duration::from_millis(33);

/// Text of the video area before the first frame.
pub const WAITING_FOR_VIDEO: &str = "waiting for video";

/// Weight of the newest frame interval in the frame rate average.
const FPS_WEIGHT: f32 = 0.1;

/// What the UI keeps between two ticks.
pub struct ViewState {
    /// The choices of the task panel.
    pub model: PanelModel,
    texture: Option<TextureHandle>,
    frame_size: Vec2,
    detection: Option<Detection>,
    last_frame_ms: Option<u64>,
    fps: Option<f32>,
}

impl std::fmt::Debug for ViewState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewState")
            .field("model", &self.model)
            .field("has_texture", &self.texture.is_some())
            .field("frame_size", &self.frame_size)
            .field("detection", &self.detection)
            .field("fps", &self.fps)
            .finish_non_exhaustive()
    }
}

impl ViewState {
    /// Make the state and send the first request of the panel to the worker.
    pub fn new(sink: &RequestSink) -> Self {
        let mut model = PanelModel::default();
        sink.apply(&mut model);
        Self {
            model,
            texture: None,
            frame_size: Vec2::ZERO,
            detection: None,
            last_frame_ms: None,
            fps: None,
        }
    }

    /// The video frame rate, averaged. `None` before the second frame.
    pub fn fps(&self) -> Option<f32> {
        self.fps
    }

    /// Take the newest frame, if any, and upload it. Never blocks.
    #[allow(clippy::cast_precision_loss)] // Frame sizes are far below 2^24.
    fn pull_frame(&mut self, ctx: &Context, frames: &Latest<Frame>, now_ms: u64) {
        if let Take::Value(frame) = frames.take_timeout(Duration::ZERO) {
            self.texture = Some(upload_frame(ctx, &frame, self.texture.take()));
            self.frame_size = Vec2::new(frame.width as f32, frame.height as f32);
            self.fps = smooth_fps(self.fps, self.last_frame_ms, now_ms);
            self.last_frame_ms = Some(now_ms);
        }
    }

    /// Take the newest detection, if any. Never blocks.
    fn pull_detection(&mut self, results: &Latest<Detection>) {
        if let Take::Value(detection) = results.take_timeout(Duration::ZERO) {
            self.detection = Some(detection);
        }
    }

    /// The text of the status bar.
    fn status(&self, now_ms: u64, stats: &Stats, startup_error: Option<&str>) -> String {
        let run_error = self
            .detection
            .as_ref()
            .and_then(|detection| detection.output.as_ref().err())
            .map(String::as_str);
        status_line(
            self.detection.as_ref().map(|d| d.age_ms(now_ms)),
            self.detection.as_ref().map(Detection::inference_ms),
            stats.frames_dropped,
            self.fps,
            startup_error.or(run_error),
        )
    }
}

/// Mix the interval to the last frame into the frame rate average.
///
/// Without a last frame the rate stays as it is. A zero interval is ignored.
#[allow(clippy::cast_precision_loss)] // A frame interval is far below 2^24 ms.
fn smooth_fps(fps: Option<f32>, last_ms: Option<u64>, now_ms: u64) -> Option<f32> {
    let interval = last_ms.map_or(0, |last| now_ms.saturating_sub(last));
    if interval == 0 {
        return fps;
    }
    let instant = 1000.0 / interval as f32;
    Some(fps.map_or(instant, |old| old + (instant - old) * FPS_WEIGHT))
}

/// What one tick reads from the rest of the program.
#[derive(Clone, Copy)]
pub struct FrameTickInput<'a> {
    /// Slot of the newest video frame.
    pub frames: &'a Latest<Frame>,
    /// Slot of the newest model result.
    pub results: &'a Latest<Detection>,
    /// Sends the request of the panel to the worker.
    pub sink: &'a RequestSink,
    /// Time source of the UI.
    pub clock: &'a dyn Clock,
    /// Counters of the worker.
    pub stats: Stats,
    /// Error text from the start of the program, for example a failed engine check.
    pub startup_error: Option<&'a str>,
}

impl std::fmt::Debug for FrameTickInput<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrameTickInput")
            .field("stats", &self.stats)
            .field("startup_error", &self.startup_error)
            .finish_non_exhaustive()
    }
}

/// Draw the task panel. Send the new request when the user changed something.
fn task_panel(ui: &mut Ui, model: &mut PanelModel, sink: &RequestSink) {
    if show_task_panel(ui, model) {
        sink.apply(model);
    }
}

/// Draw the video with the overlay, or the waiting text before the first frame.
fn video_area(ui: &mut Ui, state: &ViewState, now_ms: u64) {
    match &state.texture {
        Some(texture) => {
            video_ui(
                ui,
                texture,
                state.frame_size,
                state.detection.as_ref(),
                now_ms,
                &state.model.draw,
            );
        }
        None => {
            ui.label(WAITING_FOR_VIDEO);
        }
    }
}

/// Run one tick of the window.
///
/// Take the newest frame and the newest detection without blocking. Draw the status bar, the
/// side panel and the video. Ask for the next repaint.
pub fn frame_tick(ui: &mut Ui, state: &mut ViewState, input: &FrameTickInput<'_>) {
    let now_ms = input.clock.now_ms();
    state.pull_frame(ui.ctx(), input.frames, now_ms);
    state.pull_detection(input.results);
    let status = state.status(now_ms, &input.stats, input.startup_error);
    Panel::bottom("status").show(ui, |ui| {
        ui.label(status);
    });
    Panel::left("task").show(ui, |ui| task_panel(ui, &mut state.model, input.sink));
    CentralPanel::default().show(ui, |ui| video_area(ui, state, now_ms));
    ui.ctx().request_repaint_after(REPAINT_AFTER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{count, run_shapes, texts};
    use egui::Shape;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;
    use lens_core::parse::parse_output;
    use lens_pipeline::RequestCell;
    use lens_pipeline::fakes::{FakeClock, generated_frame};
    use std::sync::Arc;

    const FIXTURE: &str = include_str!("../../lens-core/tests/data/mirage_raw_outputs.json");

    /// Slots, clock and sink that a test feeds.
    struct Rig {
        frames: Arc<Latest<Frame>>,
        results: Arc<Latest<Detection>>,
        cell: RequestCell,
        sink: RequestSink,
        clock: Arc<FakeClock>,
        stats: Stats,
        startup_error: Option<String>,
    }

    impl Rig {
        fn new() -> Self {
            let cell = RequestCell::default();
            Self {
                frames: Arc::new(Latest::new()),
                results: Arc::new(Latest::new()),
                sink: RequestSink::new(cell.clone()),
                cell,
                clock: Arc::new(FakeClock::new(1_000)),
                stats: Stats::default(),
                startup_error: None,
            }
        }

        fn input(&self) -> FrameTickInput<'_> {
            FrameTickInput {
                frames: &self.frames,
                results: &self.results,
                sink: &self.sink,
                clock: &*self.clock,
                stats: self.stats,
                startup_error: self.startup_error.as_deref(),
            }
        }

        fn state(&self) -> ViewState {
            ViewState::new(&self.sink)
        }
    }

    /// A detection from a run of the real fixture, with a fixed timing.
    fn detection(run: &str, captured_ms: u64) -> Detection {
        let mut runs: std::collections::BTreeMap<String, serde_json::Value> =
            serde_json::from_str(FIXTURE).unwrap();
        let result = runs.remove(run).unwrap()["result"].to_string();
        Detection {
            frame_id: 1,
            frame_captured_ms: captured_ms,
            started_ms: captured_ms + 10,
            finished_ms: captured_ms + 200,
            request: lens_core::task::TaskRequest::default(),
            output: Ok(parse_output(&result).unwrap()),
        }
    }

    fn failed(text: &str) -> Detection {
        Detection {
            output: Err(text.to_owned()),
            ..detection("01_default_full", 1_000)
        }
    }

    /// Run one headless tick and return the shapes.
    fn tick(rig: &Rig, state: &mut ViewState) -> Vec<Shape> {
        let ctx = Context::default();
        run_shapes(&ctx, |ui| frame_tick(ui, state, &rig.input()))
    }

    fn is_image(shape: &Shape) -> bool {
        matches!(shape, Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default())
    }

    #[test]
    fn shows_the_waiting_texts_before_any_frame_or_result() {
        let rig = Rig::new();
        let mut state = rig.state();
        let found = texts(&tick(&rig, &mut state));
        assert!(found.contains(&WAITING_FOR_VIDEO.to_owned()));
        assert!(found.contains(&crate::status::WAITING.to_owned()));
    }

    #[test]
    fn takes_only_the_newest_frame_and_empties_the_slot() {
        let rig = Rig::new();
        rig.frames.put(generated_frame(1, 8, 6));
        rig.frames.put(generated_frame(2, 16, 12));
        let mut state = rig.state();
        let found = tick(&rig, &mut state);
        assert_eq!(state.frame_size, Vec2::new(16.0, 12.0));
        assert_eq!(rig.frames.take_timeout(Duration::ZERO), Take::Timeout);
        assert_eq!(rig.frames.dropped(), 1);
        assert_eq!(count(&found, is_image), 1);
        assert!(!texts(&found).contains(&WAITING_FOR_VIDEO.to_owned()));
    }

    #[test]
    fn does_not_block_on_empty_slots() {
        let rig = Rig::new();
        let mut state = rig.state();
        tick(&rig, &mut state);
        assert!(state.texture.is_none());
        assert!(state.detection.is_none());
    }

    #[test]
    fn keeps_the_last_frame_when_no_new_frame_comes() {
        let rig = Rig::new();
        let mut state = rig.state();
        rig.frames.put(generated_frame(1, 8, 6));
        tick(&rig, &mut state);
        let found = tick(&rig, &mut state);
        assert_eq!(count(&found, is_image), 1);
    }

    #[test]
    fn draws_the_boxes_and_the_status_of_a_detection() {
        let rig = Rig::new();
        rig.frames.put(generated_frame(1, 64, 48));
        rig.results.put(detection("01_default_full", 1_000));
        let mut state = rig.state();
        rig.clock.advance(300);
        let found = tick(&rig, &mut state);
        let boxes = found
            .iter()
            .filter(|s| matches!(s, Shape::Rect(r) if (r.stroke.width - 2.0).abs() < 0.01))
            .count();
        assert_eq!(boxes, 7);
        let status = texts(&found)
            .into_iter()
            .find(|text| text.starts_with("result age"))
            .unwrap();
        assert_eq!(status, "result age 300 ms | inference 190 ms | dropped 0");
        assert_eq!(rig.results.take_timeout(Duration::ZERO), Take::Timeout);
    }

    #[test]
    fn a_failed_run_shows_its_error_in_the_status_bar() {
        let rig = Rig::new();
        rig.results.put(failed("engine broke"));
        let mut state = rig.state();
        let found = texts(&tick(&rig, &mut state));
        assert!(found.contains(&"error: engine broke".to_owned()));
    }

    #[test]
    fn a_startup_error_wins_over_a_run_error() {
        let mut rig = Rig::new();
        rig.startup_error = Some("telemetry is on".to_owned());
        rig.results.put(failed("engine broke"));
        let mut state = rig.state();
        let found = texts(&tick(&rig, &mut state));
        assert!(found.contains(&"error: telemetry is on".to_owned()));
    }

    #[test]
    fn the_status_bar_shows_the_dropped_count_from_the_stats() {
        let mut rig = Rig::new();
        rig.stats.frames_dropped = 41;
        rig.results.put(detection("01_default_full", 1_000));
        let mut state = rig.state();
        let found = texts(&tick(&rig, &mut state));
        assert!(found.iter().any(|text| text.contains("dropped 41")));
    }

    #[test]
    fn a_tick_asks_for_the_next_repaint() {
        let rig = Rig::new();
        let mut state = rig.state();
        let ctx = Context::default();
        let mut repaint = Duration::ZERO;
        // The first passes ask for an immediate repaint. The third pass is settled.
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                frame_tick(ui, &mut state, &rig.input());
            });
            output.textures_delta.clear();
            repaint = output
                .viewport_output
                .values()
                .next()
                .unwrap()
                .repaint_delay;
        }
        assert_eq!(repaint, REPAINT_AFTER);
    }

    #[test]
    fn new_state_sends_the_first_request_of_the_panel() {
        let rig = Rig::new();
        assert_eq!(rig.cell.get().options.to_json(), "{}");
        let state = rig.state();
        assert_eq!(rig.cell.get(), state.model.to_request().unwrap());
        assert_ne!(rig.cell.get().options.to_json(), "{}");
    }

    #[test]
    fn a_panel_click_sends_the_new_request_to_the_worker() {
        let rig = Rig::new();
        let state = rig.state();
        let before = rig.cell.get();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .build_ui_state(
                |ui, (state, rig): &mut (ViewState, Rig)| frame_tick(ui, state, &rig.input()),
                (state, rig),
            );
        harness.run();
        harness.get_by_label("Full").click();
        harness.run();
        let (state, rig) = harness.state();
        assert_ne!(rig.cell.get(), before);
        assert_eq!(rig.cell.get(), state.model.to_request().unwrap());
    }

    #[test]
    fn untouched_panel_keeps_the_request() {
        let rig = Rig::new();
        let state = rig.state();
        let before = rig.cell.get();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(900.0, 700.0))
            .build_ui_state(
                |ui, (state, rig): &mut (ViewState, Rig)| frame_tick(ui, state, &rig.input()),
                (state, rig),
            );
        harness.run();
        assert_eq!(harness.state().1.cell.get(), before);
    }

    #[test]
    fn smooth_fps_covers_each_case() {
        let cases = [
            (None, None, 100, None),
            (Some(25.0), None, 100, Some(25.0)),
            (None, Some(100), 140, Some(25.0)),
            (Some(20.0), Some(100), 140, Some(20.5)),
            (Some(20.0), Some(100), 100, Some(20.0)),
            (None, Some(100), 100, None),
        ];
        for (fps, last, now, expected) in cases {
            let got = smooth_fps(fps, last, now);
            match (got, expected) {
                (Some(a), Some(b)) => assert!((a - b).abs() < 0.01, "{got:?} vs {expected:?}"),
                _ => assert_eq!(got, expected),
            }
        }
    }

    #[test]
    fn the_state_reports_the_frame_rate_after_two_frames() {
        let rig = Rig::new();
        let mut state = rig.state();
        assert_eq!(state.fps(), None);
        rig.frames.put(generated_frame(1, 8, 6));
        tick(&rig, &mut state);
        assert_eq!(state.fps(), None);
        rig.clock.advance(40);
        rig.frames.put(generated_frame(2, 8, 6));
        tick(&rig, &mut state);
        assert!((state.fps().unwrap() - 25.0).abs() < 0.01);
    }
}
