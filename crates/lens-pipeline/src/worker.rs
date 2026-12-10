//! The inference worker: one thread that runs the model on the newest frame.

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use lens_core::output::Output;
use lens_core::parse::parse_output;

use crate::clock::Clock;
use crate::frame::Frame;
use crate::infer::{Detection, InferError, Inferer, RequestCell};
use crate::latest::{Latest, Take};

/// How long the worker waits for a frame before it looks again.
const IDLE_WAIT: Duration = Duration::from_secs(1);

/// Counters of the worker at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Number of model runs, with or without error.
    pub runs: u64,
    /// Number of runs whose result is an error (engine or parse), and failed starts.
    pub errors: u64,
    /// Duration of the last run in milliseconds.
    pub last_inference_ms: u64,
    /// Number of frames that were replaced before the worker read them.
    pub frames_dropped: u64,
}

#[derive(Debug, Default)]
struct Counters {
    runs: AtomicU64,
    errors: AtomicU64,
    last_inference_ms: AtomicU64,
}

impl Counters {
    fn record(&self, detection: &Detection) {
        self.runs.fetch_add(1, Ordering::Relaxed);
        self.errors
            .fetch_add(u64::from(detection.output.is_err()), Ordering::Relaxed);
        self.last_inference_ms
            .store(detection.inference_ms(), Ordering::Relaxed);
    }

    fn record_failed_start(&self) {
        self.errors.fetch_add(1, Ordering::Relaxed);
    }

    fn snapshot(&self, frames_dropped: u64) -> Stats {
        Stats {
            runs: self.runs.load(Ordering::Relaxed),
            errors: self.errors.load(Ordering::Relaxed),
            last_inference_ms: self.last_inference_ms.load(Ordering::Relaxed),
            frames_dropped,
        }
    }
}

/// Why the worker ended badly.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkerError {
    /// The factory could not make the engine. The worker never ran.
    #[error("the engine factory failed: {0}")]
    Factory(InferError),
    /// The worker thread panicked.
    #[error("the worker thread panicked")]
    Panicked,
}

/// Everything that the worker thread shares with the rest of the program.
///
/// It closes the result slot when it drops. So the slot also closes when the worker panics.
struct Shared {
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    request: RequestCell,
    clock: Arc<dyn Clock + Send + Sync>,
    counters: Arc<Counters>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.results.close();
    }
}

fn parse_raw(raw: Result<String, InferError>) -> Result<Output, String> {
    raw.map_err(|error| error.to_string())
        .and_then(|text| parse_output(&text).map_err(|error| error.to_string()))
}

fn run_once<I: Inferer>(inferer: &mut I, frame: &Frame, shared: &Shared) {
    let request = shared.request.get();
    let started_ms = shared.clock.now_ms();
    let raw = inferer.infer(frame, &request);
    let finished_ms = shared.clock.now_ms();
    let detection = Detection {
        frame_id: frame.id,
        frame_captured_ms: frame.captured_ms,
        started_ms,
        finished_ms,
        request,
        output: parse_raw(raw),
    };
    shared.counters.record(&detection);
    shared.results.put(detection);
}

fn step<I: Inferer>(inferer: &mut I, shared: &Shared, idle: Duration) -> ControlFlow<()> {
    match shared.frames.take_timeout(idle) {
        Take::Value(frame) => {
            run_once(inferer, &frame, shared);
            ControlFlow::Continue(())
        }
        Take::Timeout => ControlFlow::Continue(()),
        Take::Closed => ControlFlow::Break(()),
    }
}

fn serve<I: Inferer>(inferer: &mut I, shared: &Shared) {
    while step(inferer, shared, IDLE_WAIT).is_continue() {}
}

fn worker_main<I: Inferer>(
    factory: impl FnOnce() -> Result<I, InferError>,
    shared: &Shared,
) -> Result<(), InferError> {
    let outcome = factory().map(|mut inferer| serve(&mut inferer, shared));
    if outcome.is_err() {
        shared.counters.record_failed_start();
    }
    outcome
}

/// Handle of a running worker.
#[derive(Debug)]
pub struct WorkerHandle {
    frames: Arc<Latest<Frame>>,
    counters: Arc<Counters>,
    join: JoinHandle<Result<(), InferError>>,
}

impl WorkerHandle {
    /// Read the counters.
    pub fn stats(&self) -> Stats {
        self.counters.snapshot(self.frames.dropped())
    }

    /// Close the frame slot and wait for the worker thread to end.
    ///
    /// The worker finishes the run in progress. Then it closes the result slot.
    pub fn stop(self) -> Result<(), WorkerError> {
        self.frames.close();
        match self.join.join() {
            Ok(outcome) => outcome.map_err(WorkerError::Factory),
            Err(_) => Err(WorkerError::Panicked),
        }
    }
}

/// Start the inference worker thread.
///
/// The `factory` runs inside the new thread. So the engine value never moves between threads.
/// Only this thread calls the engine. The worker takes the newest frame from `frames`, runs the
/// model with the request from `request`, and puts each `Detection` in `results`. It closes
/// `results` when it ends.
pub fn spawn_worker<I: Inferer>(
    factory: impl FnOnce() -> Result<I, InferError> + Send + 'static,
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    request: RequestCell,
    clock: Arc<dyn Clock + Send + Sync>,
) -> WorkerHandle {
    let counters = Arc::new(Counters::default());
    let shared = Shared {
        frames: Arc::clone(&frames),
        results,
        request,
        clock,
        counters: Arc::clone(&counters),
    };
    let join = std::thread::spawn(move || worker_main(factory, &shared));
    WorkerHandle {
        frames,
        counters,
        join,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeClock, FakeInferer, generated_frame};

    fn shared(clock: &Arc<FakeClock>) -> Shared {
        Shared {
            frames: Arc::new(Latest::new()),
            results: Arc::new(Latest::new()),
            request: RequestCell::default(),
            clock: clock.clone(),
            counters: Arc::new(Counters::default()),
        }
    }

    #[test]
    fn step_continues_on_timeout_and_runs_on_frame_and_breaks_on_close() {
        let clock = Arc::new(FakeClock::new(0));
        let shared = shared(&clock);
        let mut inferer = FakeInferer::repeating("{}", Arc::clone(&clock), 3);
        let idle = Duration::ZERO;
        assert_eq!(step(&mut inferer, &shared, idle), ControlFlow::Continue(()));
        assert_eq!(shared.counters.snapshot(0).runs, 0);
        shared.frames.put(generated_frame(2, 1, 1));
        assert_eq!(step(&mut inferer, &shared, idle), ControlFlow::Continue(()));
        assert_eq!(shared.counters.snapshot(0).runs, 1);
        shared.frames.close();
        assert_eq!(step(&mut inferer, &shared, idle), ControlFlow::Break(()));
    }

    #[test]
    fn stats_snapshot_includes_the_dropped_count() {
        let counters = Counters::default();
        assert_eq!(counters.snapshot(4).frames_dropped, 4);
        assert_eq!(counters.snapshot(0), Stats::default());
    }
}
