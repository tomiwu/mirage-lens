//! Demo mode: a generated video and a fake model that replays recorded Mirage outputs.
//!
//! The demo needs no camera, no engine and no weights. The caller picks the clock and the
//! pause. The app uses the real ones. Tests use `FakeClock` for both.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::clock::{Clock, Pause};
use crate::fakes::{FakeInferer, generated_frame};
use crate::frame::Frame;
use crate::infer::InferError;
use crate::source::{FrameSource, SourceError};

/// The recorded Mirage outputs. It is the fixture of `lens-core`.
pub const DEMO_OUTPUTS: &str = include_str!("../../lens-core/tests/data/mirage_raw_outputs.json");

/// Time between two demo frames in milliseconds. It gives 25 frames a second.
pub const FRAME_INTERVAL_MS: u64 = 40;

/// Time that one fake model run takes in milliseconds.
pub const INFERENCE_MS: u64 = 150;

/// Width of a demo frame in pixels.
pub const FRAME_WIDTH: u32 = 640;

/// Height of a demo frame in pixels.
pub const FRAME_HEIGHT: u32 = 360;

/// A source of generated frames at 25 frames a second. It never ends.
#[derive(Debug)]
pub struct DemoSource<C, P> {
    clock: Arc<C>,
    pause: Arc<P>,
    last_id: u64,
}

impl<C: Clock, P: Pause> DemoSource<C, P> {
    /// Make a source. `clock` stamps the frames. `pause` sets the pace.
    pub fn new(clock: Arc<C>, pause: Arc<P>) -> Self {
        Self {
            clock,
            pause,
            last_id: 0,
        }
    }
}

impl<C: Clock, P: Pause> FrameSource for DemoSource<C, P> {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        self.pause.pause_ms(FRAME_INTERVAL_MS);
        self.last_id += 1;
        Ok(Some(Frame {
            captured_ms: self.clock.now_ms(),
            ..generated_frame(self.last_id, FRAME_WIDTH, FRAME_HEIGHT)
        }))
    }
}

/// The raw `result` text of each run in `json`, in the order of the run names.
pub fn recorded_outputs(json: &str) -> Result<Vec<String>, InferError> {
    let runs: BTreeMap<String, Value> = serde_json::from_str(json)
        .map_err(|error| InferError::Engine(format!("demo outputs: {error}")))?;
    Ok(runs
        .values()
        .filter_map(|run| run.get("result"))
        .map(Value::to_string)
        .collect())
}

/// A fake model that replays the recorded outputs in a cycle. Each run takes `INFERENCE_MS`.
pub fn demo_inferer<P: Pause + 'static>(
    json: &str,
    pause: Arc<P>,
) -> Result<FakeInferer, InferError> {
    recorded_outputs(json)
        .map(|outputs| FakeInferer::new(outputs.into_iter().map(Ok).collect(), pause, INFERENCE_MS))
}

/// The two parts of the demo: the source, and the factory of the model for the worker thread.
pub fn demo_parts<C: Clock, P: Pause + 'static>(
    clock: Arc<C>,
    pause: Arc<P>,
) -> (
    DemoSource<C, P>,
    impl FnOnce() -> Result<FakeInferer, InferError> + Send + 'static,
) {
    let model_pause = Arc::clone(&pause);
    (DemoSource::new(clock, pause), move || {
        demo_inferer(DEMO_OUTPUTS, model_pause)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::SleepPause;
    use crate::fakes::FakeClock;
    use crate::infer::Inferer;
    use lens_core::parse::parse_output;
    use lens_core::task::TaskRequest;

    #[test]
    fn the_source_gives_numbered_frames_at_25_fps_with_the_clock_time() {
        let clock = Arc::new(FakeClock::new(1_000));
        let mut source = DemoSource::new(Arc::clone(&clock), Arc::clone(&clock));
        let first = source.next_frame().unwrap().unwrap();
        let second = source.next_frame().unwrap().unwrap();
        assert_eq!((first.id, second.id), (1, 2));
        assert_eq!((first.width, first.height), (FRAME_WIDTH, FRAME_HEIGHT));
        assert_eq!(first.captured_ms, 1_040);
        assert_eq!(second.captured_ms, 1_080);
        assert_ne!(first.rgb, second.rgb);
    }

    #[test]
    fn the_recorded_outputs_all_parse_and_keep_the_run_order() {
        let outputs = recorded_outputs(DEMO_OUTPUTS).unwrap();
        assert_eq!(outputs.len(), 13);
        for output in &outputs {
            assert!(parse_output(output).is_ok(), "{output}");
        }
    }

    #[test]
    fn bad_recorded_outputs_give_an_error() {
        let error = recorded_outputs("[]").unwrap_err();
        assert!(error.to_string().starts_with("engine error: demo outputs:"));
        assert_eq!(recorded_outputs(r#"{"a":{"ms":1}}"#), Ok(Vec::new()));
    }

    #[test]
    fn the_demo_model_replays_the_outputs_in_a_cycle_and_takes_150_ms() {
        let clock = Arc::new(FakeClock::new(0));
        let mut model = demo_inferer(DEMO_OUTPUTS, Arc::clone(&clock)).unwrap();
        let frame = generated_frame(1, 4, 4);
        let outputs = recorded_outputs(DEMO_OUTPUTS).unwrap();
        for index in 0..=outputs.len() {
            let raw = model.infer(&frame, &TaskRequest::default()).unwrap();
            assert_eq!(raw, outputs[index % outputs.len()]);
        }
        assert_eq!(clock.now_ms(), 14 * INFERENCE_MS);
    }

    #[test]
    fn a_demo_model_with_bad_outputs_fails_to_start() {
        let result = demo_inferer("[]", Arc::new(FakeClock::new(0)));
        assert!(matches!(result, Err(InferError::Engine(_))));
    }

    #[test]
    fn the_parts_make_a_source_and_a_model_on_the_same_pause() {
        let clock = Arc::new(FakeClock::new(0));
        let (mut source, factory) = demo_parts(Arc::clone(&clock), Arc::clone(&clock));
        let frame = source.next_frame().unwrap().unwrap();
        let mut model = factory().unwrap();
        model.infer(&frame, &TaskRequest::default()).unwrap();
        assert_eq!(clock.now_ms(), FRAME_INTERVAL_MS + INFERENCE_MS);
    }

    #[test]
    fn the_real_pause_accepts_a_zero_wait() {
        SleepPause.pause_ms(0);
    }
}
