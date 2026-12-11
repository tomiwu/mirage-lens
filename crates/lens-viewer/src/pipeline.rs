//! The wiring of the threads: source, slots and worker.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use lens_core::config::{Camera, Config};
use lens_pipeline::demo::demo_parts;
use lens_pipeline::{
    Clock, Detection, Frame, FrameSource, InferError, Inferer, Latest, LazySource, Pause,
    RequestCell, SourceError, SourceExit, Stats, SystemClock, WorkerHandle, run_source,
    spawn_worker,
};
use lens_rtsp::{RetryPolicy, RtspSource};

use crate::error::ViewerError;

/// The slots, the request cell and the two threads. Dropping it stops and joins both threads.
#[derive(Debug)]
pub struct Pipeline {
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    request: RequestCell,
    stop: Arc<AtomicBool>,
    source_error: Arc<Mutex<Option<String>>>,
    source: Option<JoinHandle<SourceExit>>,
    worker: Option<WorkerHandle>,
}

impl Pipeline {
    /// The slot of the newest frame.
    pub fn frames(&self) -> &Latest<Frame> {
        &self.frames
    }

    /// The slot of the newest result. The UI reads only this slot of the model side.
    pub fn results(&self) -> &Latest<Detection> {
        &self.results
    }

    /// The request cell that the worker reads.
    pub fn request(&self) -> RequestCell {
        self.request.clone()
    }

    /// The counters of the worker. All zero after `shutdown`.
    pub fn stats(&self) -> Stats {
        self.worker
            .as_ref()
            .map(WorkerHandle::stats)
            .unwrap_or_default()
    }

    /// The text of the error that stopped the source, if it stopped with one.
    ///
    /// The text holds no credential and no URL.
    pub fn source_error(&self) -> Option<String> {
        self.source_error.lock().ok().and_then(|slot| slot.clone())
    }

    /// Wait until the source has stopped with an error. Give up after `limit`. For tests.
    #[cfg(test)]
    pub(crate) fn wait_source_error(&self, limit: std::time::Duration) -> Option<String> {
        let start = std::time::Instant::now();
        while self.source_error().is_none() && start.elapsed() < limit {
            std::thread::yield_now();
        }
        self.source_error()
    }

    /// Stop the source and the worker, and join both threads. A second call does nothing.
    pub fn shutdown(&mut self) -> Result<(), ViewerError> {
        self.stop.store(true, Ordering::Release);
        let source = join_source(self.source.take());
        let worker = stop_worker(self.worker.take());
        source.and(worker)
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // The error has no place to go here. `shutdown` already reported it, or nobody asked.
        let _ = self.shutdown();
    }
}

fn join_source(handle: Option<JoinHandle<SourceExit>>) -> Result<(), ViewerError> {
    handle.map_or(Ok(()), |handle| {
        handle
            .join()
            .map(drop)
            .map_err(|_| ViewerError::SourcePanicked)
    })
}

fn stop_worker(handle: Option<WorkerHandle>) -> Result<(), ViewerError> {
    handle.map_or(Ok(()), |handle| handle.stop().map_err(ViewerError::from))
}

/// Start the source thread and the worker thread on `source` and on the engine from `factory`.
///
/// The worker makes the inferer on its own thread. Only that thread calls it.
pub fn spawn_pipeline<S, I, F>(
    source: S,
    factory: F,
    request: RequestCell,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Pipeline
where
    S: FrameSource + Send + 'static,
    I: Inferer,
    F: FnOnce() -> Result<I, InferError> + Send + 'static,
{
    spawn_with_stop(Arc::default(), source, factory, request, clock)
}

/// Like `spawn_pipeline`, but the caller gives the stop flag.
///
/// A source that waits (in a back-off or in a read) must look at the same flag. Then `shutdown`
/// does not hang.
pub fn spawn_with_stop<S, I, F>(
    stop: Arc<AtomicBool>,
    mut source: S,
    factory: F,
    request: RequestCell,
    clock: Arc<dyn Clock + Send + Sync>,
) -> Pipeline
where
    S: FrameSource + Send + 'static,
    I: Inferer,
    F: FnOnce() -> Result<I, InferError> + Send + 'static,
{
    let frames = Arc::new(Latest::new());
    let results = Arc::new(Latest::new());
    let source_error = Arc::new(Mutex::new(None));
    let worker = spawn_worker(
        factory,
        Arc::clone(&frames),
        Arc::clone(&results),
        request.clone(),
        clock,
    );
    let source = {
        let (frames, stop) = (Arc::clone(&frames), Arc::clone(&stop));
        let error = Arc::clone(&source_error);
        std::thread::spawn(move || record_exit(&error, run_source(&mut source, &frames, &stop)))
    };
    Pipeline {
        frames,
        results,
        request,
        stop,
        source_error,
        source: Some(source),
        worker: Some(worker),
    }
}

/// Keep the error text of a failed source for the status line. Give `exit` back.
fn record_exit(slot: &Mutex<Option<String>>, exit: SourceExit) -> SourceExit {
    if let Ok(mut text) = slot.lock() {
        *text = exit.failure_text();
    }
    exit
}

/// An inferer that does not exist. It has no value, so nobody can call it.
#[derive(Debug)]
pub enum NoInferer {}

impl Inferer for NoInferer {
    fn infer(
        &mut self,
        _frame: &Frame,
        _request: &lens_core::task::TaskRequest,
    ) -> Result<String, InferError> {
        match *self {}
    }
}

/// The live source of the camera. It connects on the first read, so on the source thread.
///
/// The camera is read-only, and the retry policy makes at most 2 login tries.
fn live_source(
    camera: Camera,
    stop: Arc<AtomicBool>,
) -> LazySource<RtspSource, impl FnOnce() -> Result<RtspSource, SourceError>> {
    LazySource::new(move || RtspSource::connect_until(&camera, RetryPolicy::default(), stop))
}

/// Start the live pipeline: the camera of the config and the real model.
///
/// The window opens at once. The source thread connects to the camera. A failure shows in
/// `Pipeline::source_error`. The build needs the `engine` feature for the real model. Without it,
/// this returns `ViewerError::NoEngine`.
pub fn start_pipeline(config: &Config) -> Result<Pipeline, ViewerError> {
    crate::engine::factory().map(|factory| {
        let stop = Arc::new(AtomicBool::new(false));
        let source = live_source(config.camera.clone(), Arc::clone(&stop));
        spawn_with_stop(
            stop,
            source,
            factory,
            RequestCell::default(),
            Arc::new(SystemClock::new()),
        )
    })
}

/// Start the demo pipeline: generated video and a fake model that replays recorded outputs.
///
/// `clock` and `pause` set the time. The app gives the real ones. Tests give a fake clock.
pub fn start_demo<C: Clock + 'static, P: Pause + 'static>(
    clock: Arc<C>,
    pause: Arc<P>,
) -> Pipeline {
    let (source, factory) = demo_parts(Arc::clone(&clock), pause);
    spawn_pipeline(source, factory, RequestCell::default(), clock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::{Preset, TaskOptions, TaskRequest};
    use lens_pipeline::fakes::{CallLog, FakeClock, FakeInferer, FakeSource, generated_frame};
    use lens_pipeline::{SourceError, Take};
    use std::time::Duration;

    const LIMIT: Duration = Duration::from_secs(5);
    const RAW: &str = r#"{"scene":{}}"#;

    /// A source that never ends. It gives one frame for each call.
    struct Endless(u64);

    impl FrameSource for Endless {
        fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
            self.0 += 1;
            Ok(Some(generated_frame(self.0, 4, 4)))
        }
    }

    fn clock() -> Arc<FakeClock> {
        Arc::new(FakeClock::new(0))
    }

    /// A pipeline on `source` with a fake engine, and the call log of that engine.
    fn pipeline_on(source: impl FrameSource + Send + 'static) -> (Pipeline, CallLog) {
        let clock = clock();
        let engine = FakeInferer::repeating(RAW, Arc::clone(&clock), 5);
        let log = engine.log();
        let pipeline = spawn_pipeline(source, move || Ok(engine), RequestCell::default(), clock);
        (pipeline, log)
    }

    fn config() -> Config {
        Config::from_toml("[camera]\nurl = \"rtsp://192.0.2.10:554/cam\"\n").unwrap()
    }

    #[test]
    fn frames_flow_to_results_and_the_threads_stop_cleanly() {
        let (mut pipeline, log) = pipeline_on(Endless(0));
        let Take::Value(detection) = pipeline.results().take_timeout(LIMIT) else {
            panic!("no result in time");
        };
        assert!(detection.output.is_ok());
        assert!(pipeline.shutdown().is_ok());
        assert!(pipeline.shutdown().is_ok());
        assert_eq!(log.thread_ids().len(), log.frame_ids().len());
        assert!(!log.thread_ids().contains(&std::thread::current().id()));
        assert_eq!(pipeline.stats(), Stats::default());
    }

    #[test]
    fn a_source_that_ends_does_not_stop_the_worker_early() {
        let source = FakeSource::new(vec![Ok(Some(generated_frame(1, 4, 4)))]);
        let (mut pipeline, _log) = pipeline_on(source);
        assert!(matches!(
            pipeline.results().take_timeout(LIMIT),
            Take::Value(_)
        ));
        assert!(pipeline.shutdown().is_ok());
    }

    #[test]
    fn a_failed_engine_start_shows_in_shutdown() {
        let mut pipeline = spawn_pipeline::<_, FakeInferer, _>(
            FakeSource::new(vec![]),
            || Err(InferError::NotReady),
            RequestCell::default(),
            clock(),
        );
        let error = pipeline.shutdown().unwrap_err();
        assert_eq!(
            error.to_string(),
            "the engine factory failed: engine not ready"
        );
    }

    #[test]
    fn dropping_the_pipeline_joins_the_threads() {
        let (pipeline, _log) = pipeline_on(Endless(0));
        let results = Arc::clone(&pipeline.results);
        assert!(matches!(results.take_timeout(LIMIT), Take::Value(_)));
        drop(pipeline);
        // The worker thread has ended, so it has closed the result slot.
        let _ = results.take_timeout(Duration::ZERO);
        assert_eq!(results.take_timeout(Duration::ZERO), Take::Closed);
    }

    #[test]
    fn the_worker_runs_with_the_request_from_the_cell() {
        let (pipeline, _log) = pipeline_on(Endless(0));
        let request = TaskRequest {
            options: TaskOptions::preset(Preset::Full),
            form: None,
        };
        pipeline.request().set(request.clone());
        let mut used = std::iter::from_fn(|| match pipeline.results().take_timeout(LIMIT) {
            Take::Value(detection) => Some(detection.request),
            _ => None,
        });
        assert!(used.any(|used| used == request));
    }

    #[cfg(not(feature = "engine"))]
    #[test]
    fn start_pipeline_says_when_the_engine_is_missing() {
        let error = start_pipeline(&config()).unwrap_err();
        assert!(matches!(error, ViewerError::NoEngine), "{error}");
    }

    #[test]
    fn the_demo_pipeline_runs_with_fakes_and_stops_cleanly() {
        let clock = clock();
        let mut pipeline = start_demo(Arc::clone(&clock), Arc::clone(&clock));
        let Take::Value(detection) = pipeline.results().take_timeout(LIMIT) else {
            panic!("no result in time");
        };
        assert!(detection.output.is_ok());
        assert!(detection.inference_ms() >= lens_pipeline::demo::INFERENCE_MS);
        assert!(pipeline.shutdown().is_ok());
    }

    /// A source that waits until the stop flag is set. It is a stand-in for a back-off or a read.
    /// It sends on `entered` when its wait starts.
    struct Waiting {
        stop: Arc<AtomicBool>,
        entered: std::sync::mpsc::Sender<()>,
    }

    impl FrameSource for Waiting {
        fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
            let _ = self.entered.send(());
            while !self.stop.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            Ok(None)
        }
    }

    /// A pipeline on a lazy source that connects with `connect`.
    fn lazy_pipeline<S: FrameSource + Send + 'static>(
        stop: Arc<AtomicBool>,
        connect: impl FnOnce() -> Result<S, SourceError> + Send + 'static,
    ) -> Pipeline {
        let clock = clock();
        let engine = FakeInferer::repeating(RAW, Arc::clone(&clock), 5);
        let source = LazySource::new(connect);
        spawn_with_stop(
            stop,
            source,
            move || Ok(engine),
            RequestCell::default(),
            clock,
        )
    }

    #[test]
    fn a_lazy_source_connects_on_the_source_thread_and_frames_reach_the_results() {
        let seen: Arc<Mutex<Vec<std::thread::ThreadId>>> = Arc::default();
        let log = Arc::clone(&seen);
        let mut pipeline = lazy_pipeline(Arc::default(), move || {
            log.lock().unwrap().push(std::thread::current().id());
            Ok(FakeSource::new(vec![Ok(Some(generated_frame(7, 4, 4)))]))
        });
        let Take::Value(detection) = pipeline.results().take_timeout(LIMIT) else {
            panic!("no result in time");
        };
        assert_eq!(detection.frame_id, 7);
        assert!(pipeline.shutdown().is_ok());
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        assert_ne!(seen[0], std::thread::current().id());
        assert_eq!(pipeline.source_error(), None);
    }

    #[test]
    fn a_failed_source_gives_an_error_text_without_url_or_user_info() {
        let mut pipeline = lazy_pipeline(Arc::default(), || -> Result<FakeSource, _> {
            Err(SourceError::AuthRejected)
        });
        let text = pipeline.wait_source_error(LIMIT).unwrap();
        assert!(pipeline.shutdown().is_ok());
        assert_eq!(text, "source rejected the login");
        assert!(!text.contains("rtsp://") && !text.contains('@'), "{text}");
    }

    #[test]
    fn the_stop_flag_ends_a_source_that_waits() {
        let stop = Arc::new(AtomicBool::new(false));
        let (entered, waits) = std::sync::mpsc::channel();
        let waiting = Waiting {
            stop: Arc::clone(&stop),
            entered,
        };
        let mut pipeline = lazy_pipeline(stop, move || Ok(waiting));
        waits.recv_timeout(LIMIT).unwrap();
        // The source waits now. `shutdown` sets the flag, the source ends and the join returns.
        assert!(pipeline.shutdown().is_ok());
        assert_eq!(pipeline.source_error(), None);
    }

    #[test]
    fn record_exit_keeps_only_a_failure() {
        let slot = Mutex::new(None);
        assert_eq!(record_exit(&slot, SourceExit::Ended), SourceExit::Ended);
        assert_eq!(*slot.lock().unwrap(), None);
        let failed = SourceExit::Failed(SourceError::Disconnected);
        assert_eq!(record_exit(&slot, failed.clone()), failed);
        assert_eq!(slot.lock().unwrap().as_deref(), Some("source disconnected"));
    }
}
