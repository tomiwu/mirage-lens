//! The whole pipeline with fakes and no window: generated source, newest-wins slots, worker with
//! a fake model, and the UI tick on a headless egui context. Time comes from a fake clock.
#![allow(clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use egui::{Context, RawInput, Rect, Shape, pos2, vec2};
use lens_app::{FrameTickInput, RequestSink, ViewState, frame_tick};
use lens_core::parse::parse_output;
use lens_core::task::Preset;
use lens_pipeline::demo::{DEMO_OUTPUTS, demo_inferer, recorded_outputs};
use lens_pipeline::fakes::{FakeClock, generated_frame};
use lens_pipeline::{
    Clock, Detection, Frame, FrameSource, Latest, RequestCell, SourceError, SourceExit, Take,
    WorkerHandle, run_source, spawn_worker,
};

const LIMIT: Duration = Duration::from_secs(5);

/// A generated source that makes one frame for each `go` message. It tells the test when the
/// frame before is in the slot, so the test needs no sleep.
struct SteppedSource {
    go: Receiver<()>,
    ready: Sender<u64>,
    clock: Arc<FakeClock>,
    last_id: u64,
}

impl FrameSource for SteppedSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        // The loop calls this again only after it put the last frame in the slot.
        let _ = self.ready.send(self.last_id);
        if self.go.recv_timeout(LIMIT).is_err() {
            return Ok(None);
        }
        self.last_id += 1;
        Ok(Some(Frame {
            captured_ms: self.clock.now_ms(),
            ..generated_frame(self.last_id, 64, 48)
        }))
    }
}

/// Everything of one run, and the hands that the test uses to drive it.
struct Rig {
    clock: Arc<FakeClock>,
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    sink: RequestSink,
    state: ViewState,
    go: Sender<()>,
    ready: Receiver<u64>,
    entered: Receiver<u64>,
    release: Sender<()>,
    stop: Arc<AtomicBool>,
    source: JoinHandle<SourceExit>,
    worker: WorkerHandle,
    ctx: Context,
    made: u64,
}

impl Rig {
    fn start() -> Self {
        let clock = Arc::new(FakeClock::new(1_000));
        let frames = Arc::new(Latest::new());
        let results = Arc::new(Latest::new());
        let cell = RequestCell::default();
        let sink = RequestSink::new(cell.clone());
        let state = ViewState::new(&sink);
        let (go, go_rx) = mpsc::channel();
        let (ready_tx, ready) = mpsc::channel();
        let (entered_tx, entered) = mpsc::channel();
        let (release, release_rx) = mpsc::channel();
        let model = demo_inferer(DEMO_OUTPUTS, Arc::clone(&clock))
            .expect("the demo outputs are valid")
            .gated(entered_tx, release_rx);
        let worker = spawn_worker(
            move || Ok(model),
            Arc::clone(&frames),
            Arc::clone(&results),
            cell,
            clock.clone(),
        );
        let stop = Arc::new(AtomicBool::new(false));
        let mut source = SteppedSource {
            go: go_rx,
            ready: ready_tx,
            clock: Arc::clone(&clock),
            last_id: 0,
        };
        let source = {
            let (frames, stop) = (Arc::clone(&frames), Arc::clone(&stop));
            std::thread::spawn(move || run_source(&mut source, &frames, &stop))
        };
        // The source says "0 frames made" at its first call.
        assert_eq!(ready.recv_timeout(LIMIT), Ok(0));
        Self {
            clock,
            frames,
            results,
            sink,
            state,
            go,
            ready,
            entered,
            release,
            stop,
            source,
            worker,
            ctx: Context::default(),
            made: 0,
        }
    }

    /// Let the source make one frame, `after_ms` after the last one. Wait until it is in the slot.
    fn next_frame(&mut self, after_ms: u64) {
        self.clock.advance(after_ms);
        self.go.send(()).expect("source is alive");
        self.made += 1;
        // The source asks for the next frame only after it put this one in the slot.
        assert_eq!(self.ready.recv_timeout(LIMIT), Ok(self.made));
    }

    /// Run one tick of the window and return the shapes that it drew.
    fn tick(&mut self) -> Vec<Shape> {
        let input = FrameTickInput {
            frames: &self.frames,
            results: &self.results,
            sink: &self.sink,
            clock: &*self.clock,
            stats: self.worker.stats(),
            startup_error: None,
        };
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0))),
            ..RawInput::default()
        };
        let state = &mut self.state;
        let mut output = self.ctx.run_ui(raw, |ui| frame_tick(ui, state, &input));
        output.textures_delta.clear();
        output.shapes.into_iter().map(|c| c.shape).collect()
    }

    /// Wait for the next result. Put it back for the UI.
    fn wait_for_result(&self) -> Detection {
        let Take::Value(detection) = self.results.take_timeout(LIMIT) else {
            panic!("no result in time");
        };
        self.results.put(detection.clone());
        detection
    }

    fn finish(self) {
        self.stop.store(true, Ordering::Release);
        drop(self.go);
        assert!(matches!(
            self.source.join().expect("source thread"),
            SourceExit::Ended | SourceExit::Stopped
        ));
        self.worker.stop().expect("worker stops cleanly");
    }
}

fn texts(shapes: &[Shape]) -> Vec<String> {
    let text = |shape: &Shape| match shape {
        Shape::Text(text) => Some(text.galley.text().to_owned()),
        _ => None,
    };
    shapes.iter().filter_map(text).collect()
}

fn boxes(shapes: &[Shape]) -> usize {
    let is_box =
        |shape: &&Shape| matches!(shape, Shape::Rect(r) if (r.stroke.width - 2.0).abs() < 0.01);
    shapes.iter().filter(is_box).count()
}

fn images(shapes: &[Shape]) -> usize {
    let is_image = |shape: &&Shape| matches!(shape, Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default());
    shapes.iter().filter(is_image).count()
}

fn status(shapes: &[Shape]) -> String {
    texts(shapes)
        .into_iter()
        .find(|text| text.starts_with("result age") || text.starts_with("waiting for the first"))
        .expect("a status line")
}

impl Rig {
    /// Start run 1 on frame 1 and keep the model blocked. Put frame 2 in the slot, and show it.
    fn start_run_and_show_video(&mut self) {
        self.next_frame(0);
        assert_eq!(self.entered.recv_timeout(LIMIT), Ok(1), "the model starts");
        self.next_frame(0);
        assert_eq!(images(&self.tick()), 1);
    }

    /// Let the blocked model go on. Wait for its result. The result stays for the next tick.
    fn release_model(&self) -> Detection {
        self.release.send(()).expect("release");
        self.wait_for_result()
    }
}

#[test]
fn the_video_stays_live_while_the_model_is_blocked() {
    let mut rig = Rig::start();
    rig.start_run_and_show_video();
    for _ in 0..4 {
        rig.next_frame(40);
        let shapes = rig.tick();
        assert_eq!(images(&shapes), 1);
        assert_eq!(status(&shapes), "waiting for the first result");
    }
    let fps = rig.state.fps().expect("more than one frame");
    assert!((fps - 25.0).abs() < 0.5, "{fps}");
    assert_eq!(rig.results.take_timeout(Duration::ZERO), Take::Timeout);
    rig.release_model();
    rig.finish();
}

#[test]
fn the_status_line_shows_the_age_and_the_inference_time() {
    let mut rig = Rig::start();
    rig.start_run_and_show_video();
    let detection = rig.release_model();
    assert_eq!(detection.frame_id, 1);
    let shapes = rig.tick();
    assert_eq!(
        status(&shapes),
        "result age 150 ms | inference 150 ms | dropped 0"
    );
    rig.finish();
}

#[test]
fn the_overlay_has_the_boxes_of_the_result_and_is_gone_after_the_fade_time() {
    let mut rig = Rig::start();
    rig.start_run_and_show_video();
    let detection = rig.release_model();
    let expected = detection.output.expect("the output parses").objects.len();
    assert_eq!(expected, 7);
    assert_eq!(boxes(&rig.tick()), expected);
    // The result is 1000 ms old at the end of the full time. It is gone 1000 ms later.
    rig.clock.set(2_000);
    assert_eq!(boxes(&rig.tick()), expected);
    rig.clock.set(3_000);
    let shapes = rig.tick();
    assert_eq!(boxes(&shapes), 0);
    assert_eq!(images(&shapes), 1, "the video stays");
    assert_eq!(
        status(&shapes),
        "result age 2000 ms | inference 150 ms | dropped 0"
    );
    rig.finish();
}

#[test]
fn a_new_task_request_changes_the_next_result() {
    let mut rig = Rig::start();
    rig.start_run_and_show_video();
    let first = rig.release_model();
    assert_eq!(boxes(&rig.tick()), 7);
    rig.state.model.apply_preset(Preset::Fast);
    rig.sink.apply(&mut rig.state.model);
    let request = rig.state.model.to_request().expect("a valid request");
    assert_ne!(first.request, request);
    rig.next_frame(40);
    assert_eq!(rig.entered.recv_timeout(LIMIT), Ok(3), "run 2 starts");
    let second = rig.release_model();
    assert_eq!(second.request, request);
    assert_eq!(second.frame_id, 3);
    let second_run = recorded_outputs(DEMO_OUTPUTS).expect("outputs")[1].clone();
    let expected = parse_output(&second_run).expect("parses").objects.len();
    assert_ne!(second.output, first.output);
    assert_eq!(boxes(&rig.tick()), expected);
    rig.finish();
}
