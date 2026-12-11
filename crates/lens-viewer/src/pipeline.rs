//! The wiring of the threads: source, slots and worker.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use lens_core::config::Config;
use lens_pipeline::demo::demo_parts;
use lens_pipeline::{
    Clock, Detection, Frame, FrameSource, InferError, Inferer, Latest, Pause, RequestCell,
    SourceExit, Stats, SystemClock, WorkerHandle, run_source, spawn_worker,
};

use crate::error::ViewerError;

/// The slots, the request cell and the two threads. Dropping it stops and joins both threads.
#[derive(Debug)]
pub struct Pipeline {
    frames: Arc<Latest<Frame>>,
    results: Arc<Latest<Detection>>,
    request: RequestCell,
    stop: Arc<AtomicBool>,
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
    let stop = Arc::new(AtomicBool::new(false));
    let worker = spawn_worker(
        factory,
        Arc::clone(&frames),
        Arc::clone(&results),
        request.clone(),
        clock,
    );
    let source = {
        let (frames, stop) = (Arc::clone(&frames), Arc::clone(&stop));
        std::thread::spawn(move || run_source(&mut source, &frames, &stop))
    };
    Pipeline {
        frames,
        results,
        request,
        stop,
        source: Some(source),
        worker: Some(worker),
    }
}

/// A source that does not exist. It has no value, so nobody can call it.
#[derive(Debug)]
enum NoSource {}

impl FrameSource for NoSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, lens_pipeline::SourceError> {
        match *self {}
    }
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

/// The live source of the config. The RTSP source (issue #12) is not part of this build yet.
fn live_source(_config: &Config) -> Result<NoSource, ViewerError> {
    Err(ViewerError::LiveSourceMissing)
}

/// Start the live pipeline: the camera of the config and the real model.
///
/// The build needs the `engine` feature for the real model. Without it, this returns
/// `ViewerError::NoEngine`.
pub fn start_pipeline(config: &Config) -> Result<Pipeline, ViewerError> {
    crate::engine::factory().and_then(|factory| {
        live_source(config).map(|source| {
            spawn_pipeline(
                source,
                factory,
                RequestCell::default(),
                Arc::new(SystemClock::new()),
            )
        })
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

    #[test]
    fn the_live_source_is_missing_for_now() {
        let error = live_source(&config()).unwrap_err();
        assert!(matches!(error, ViewerError::LiveSourceMissing));
    }
}
