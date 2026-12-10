//! The worker with fakes: newest frame wins, one thread calls the model, errors do not stop it.
#![allow(clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::{self, ThreadId};
use std::time::Duration;

use lens_core::task::{Preset, TaskOptions, TaskRequest};
use lens_pipeline::fakes::{FakeClock, FakeInferer, generated_frame};
use lens_pipeline::{
    Clock, Detection, Frame, InferError, Inferer, Latest, RequestCell, Take, WorkerError,
    WorkerHandle, spawn_worker,
};

const LIMIT: Duration = Duration::from_secs(5);
const FIXTURE: &str = include_str!("../../lens-core/tests/data/mirage_raw_outputs.json");

fn fixture_output() -> String {
    let runs: serde_json::Value = serde_json::from_str(FIXTURE).expect("valid fixture");
    runs["01_default_full"]["result"].to_string()
}

struct Rig {
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    request: RequestCell,
    clock: Arc<FakeClock>,
    handle: WorkerHandle,
}

impl Rig {
    fn start<I: Inferer + 'static>(
        clock: Arc<FakeClock>,
        factory: impl FnOnce() -> Result<I, InferError> + Send + 'static,
    ) -> Self {
        let frames = Arc::new(Latest::new());
        let results = Arc::new(Latest::new());
        let request = RequestCell::default();
        let handle = spawn_worker(
            factory,
            Arc::clone(&frames),
            Arc::clone(&results),
            request.clone(),
            clock.clone(),
        );
        Self {
            frames,
            results,
            request,
            clock,
            handle,
        }
    }

    /// Put one frame and wait for its detection.
    fn detect(&self, id: u64) -> Detection {
        self.frames.put(generated_frame(id, 2, 2));
        match self.results.take_timeout(LIMIT) {
            Take::Value(detection) => detection,
            other => panic!("no detection: {other:?}"),
        }
    }
}

fn fake(script: Vec<Result<String, InferError>>, clock: &Arc<FakeClock>) -> FakeInferer {
    FakeInferer::new(script, Arc::clone(clock), 40)
}

#[test]
fn worker_publishes_a_parsed_detection_with_fake_clock_timing() {
    let clock = Arc::new(FakeClock::new(1000));
    let inferer = FakeInferer::repeating(&fixture_output(), Arc::clone(&clock), 40);
    let rig = Rig::start(clock, move || Ok(inferer));
    let detection = rig.detect(7);
    assert_eq!(detection.frame_id, 7);
    assert_eq!(detection.frame_captured_ms, 7 * 33);
    assert_eq!(detection.started_ms, 1000);
    assert_eq!(detection.finished_ms, 1040);
    assert_eq!(detection.inference_ms(), 40);
    assert_eq!(detection.age_ms(1100), 1100 - 7 * 33);
    let output = detection.output.expect("output parses");
    assert_eq!(output.objects.len(), 7);
    assert_eq!(rig.clock.now_ms(), 1040);
    let stats = rig.handle.stats();
    assert_eq!((stats.runs, stats.errors), (1, 0));
    assert_eq!(stats.last_inference_ms, 40);
    rig.handle.stop().expect("clean stop");
}

#[test]
fn newest_frame_wins_while_the_model_is_slow() {
    let clock = Arc::new(FakeClock::new(0));
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let inferer =
        FakeInferer::repeating("{}", Arc::clone(&clock), 10).gated(entered_tx, release_rx);
    let log = inferer.log();
    let rig = Rig::start(clock, move || Ok(inferer));

    rig.frames.put(generated_frame(1, 2, 2));
    assert_eq!(entered_rx.recv_timeout(LIMIT).expect("run 1 starts"), 1);
    for id in 2..=51 {
        rig.frames.put(generated_frame(id, 2, 2));
    }
    release_tx.send(()).expect("release run 1");
    assert_eq!(entered_rx.recv_timeout(LIMIT).expect("run 2 starts"), 51);
    release_tx.send(()).expect("release run 2");

    let first = rig.results.take_timeout(LIMIT);
    let second = match first {
        Take::Value(d) if d.frame_id == 1 => rig.results.take_timeout(LIMIT),
        other => other,
    };
    assert!(matches!(second, Take::Value(ref d) if d.frame_id == 51));
    assert_eq!(rig.handle.stats().frames_dropped, 49);
    assert_eq!(log.frame_ids(), vec![1, 51]);
    rig.handle.stop().expect("clean stop");
}

#[test]
fn request_change_shows_in_the_next_detection() {
    let clock = Arc::new(FakeClock::new(0));
    let inferer = FakeInferer::repeating("{}", Arc::clone(&clock), 1);
    let rig = Rig::start(clock, move || Ok(inferer));
    let first = rig.detect(1);
    assert_eq!(first.request, TaskRequest::default());
    let changed = TaskRequest {
        options: TaskOptions::preset(Preset::Fast),
        form: None,
    };
    assert_ne!(changed, TaskRequest::default());
    rig.request.set(changed.clone());
    assert_eq!(rig.detect(2).request, changed);
    rig.handle.stop().expect("clean stop");
}

#[test]
fn parse_error_and_engine_error_do_not_stop_the_worker() {
    let clock = Arc::new(FakeClock::new(0));
    let script = vec![
        Ok("not json".to_string()),
        Err(InferError::Engine("boom".to_string())),
        Err(InferError::NotReady),
        Ok(fixture_output()),
    ];
    let rig = Rig::start(Arc::clone(&clock), {
        let inferer = fake(script, &clock);
        move || Ok(inferer)
    });
    let parse = rig.detect(1).output.expect_err("parse error");
    assert!(parse.starts_with("invalid JSON"), "{parse}");
    assert_eq!(
        rig.detect(2).output.expect_err("engine error"),
        "engine error: boom"
    );
    assert_eq!(
        rig.detect(3).output.expect_err("not ready"),
        "engine not ready"
    );
    assert!(rig.detect(4).output.is_ok());
    let stats = rig.handle.stats();
    assert_eq!((stats.runs, stats.errors), (4, 3));
    rig.handle.stop().expect("clean stop");
}

#[test]
fn stop_ends_the_worker_and_closes_both_slots() {
    let clock = Arc::new(FakeClock::new(0));
    let inferer = FakeInferer::repeating("{}", Arc::clone(&clock), 1);
    let rig = Rig::start(clock, move || Ok(inferer));
    let (frames, results) = (Arc::clone(&rig.frames), Arc::clone(&rig.results));
    assert!(rig.detect(1).output.is_ok());
    rig.handle.stop().expect("clean stop");
    assert_eq!(frames.take_timeout(LIMIT), Take::Closed);
    assert_eq!(results.take_timeout(LIMIT), Take::Closed);
}

#[test]
fn only_one_thread_calls_infer_and_it_made_the_engine() {
    let clock = Arc::new(FakeClock::new(0));
    let (factory_tx, factory_rx) = mpsc::channel::<ThreadId>();
    let inferer = FakeInferer::repeating("{}", Arc::clone(&clock), 1);
    let log = inferer.log();
    let rig = Rig::start(clock, move || {
        factory_tx
            .send(thread::current().id())
            .map_err(|e| InferError::Engine(e.to_string()))?;
        Ok(inferer)
    });
    for id in 1..=5 {
        assert!(rig.detect(id).output.is_ok());
    }
    rig.handle.stop().expect("clean stop");
    let factory_thread = factory_rx.recv_timeout(LIMIT).expect("factory ran");
    let ids = log.thread_ids();
    assert_eq!(ids.len(), 5);
    assert!(ids.iter().all(|id| *id == factory_thread));
    assert_ne!(factory_thread, thread::current().id());
}

/// An engine that cannot move between threads. It holds an `Rc`.
struct LocalEngine {
    runs: Rc<Cell<u32>>,
}

impl Inferer for LocalEngine {
    fn infer(&mut self, _frame: &Frame, _request: &TaskRequest) -> Result<String, InferError> {
        self.runs.set(self.runs.get() + 1);
        Ok("{}".to_string())
    }
}

#[test]
fn engine_value_does_not_need_to_be_send() {
    let clock = Arc::new(FakeClock::new(0));
    let rig = Rig::start(clock, || {
        Ok(LocalEngine {
            runs: Rc::new(Cell::new(0)),
        })
    });
    assert!(rig.detect(1).output.is_ok());
    assert!(rig.detect(2).output.is_ok());
    rig.handle.stop().expect("clean stop");
}

#[test]
fn failed_factory_ends_the_worker_and_stop_reports_it() {
    let clock = Arc::new(FakeClock::new(0));
    let rig = Rig::start(clock, || -> Result<FakeInferer, InferError> {
        Err(InferError::NotReady)
    });
    assert_eq!(rig.results.take_timeout(LIMIT), Take::Closed);
    assert_eq!(rig.handle.stats().errors, 1);
    assert_eq!(
        rig.handle.stop(),
        Err(WorkerError::Factory(InferError::NotReady))
    );
}

#[test]
fn stop_reports_a_panic_of_the_worker() {
    let clock = Arc::new(FakeClock::new(0));
    let rig = Rig::start(clock, || -> Result<FakeInferer, InferError> {
        panic!("factory panics on purpose")
    });
    assert_eq!(rig.handle.stop(), Err(WorkerError::Panicked));
}
