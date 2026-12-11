//! `LensApp`: the `eframe` app. It holds no logic. `lens-app` draws the window.

use lens_app::{FrameTickInput, RequestSink, ViewState, frame_tick};
use lens_pipeline::SystemClock;

use crate::output::error_line;
use crate::pipeline::Pipeline;

/// The window of mirage-lens.
#[derive(Debug)]
pub struct LensApp {
    pipeline: Pipeline,
    state: ViewState,
    sink: RequestSink,
    clock: SystemClock,
    startup_error: Option<String>,
}

impl LensApp {
    /// Make the app. It sends the first request of the panel to the worker.
    pub fn new(pipeline: Pipeline, startup_error: Option<String>) -> Self {
        let sink = RequestSink::new(pipeline.request());
        Self {
            state: ViewState::new(&sink),
            pipeline,
            sink,
            clock: SystemClock::new(),
            startup_error,
        }
    }

    /// Run one tick of the window.
    pub fn tick(&mut self, ui: &mut egui::Ui) {
        let source_error = self.pipeline.source_error();
        let input = FrameTickInput {
            frames: self.pipeline.frames(),
            results: self.pipeline.results(),
            sink: &self.sink,
            clock: &self.clock,
            stats: self.pipeline.stats(),
            startup_error: self.startup_error.as_deref().or(source_error.as_deref()),
        };
        frame_tick(ui, &mut self.state, &input);
    }

    /// Stop and join the threads. Print the error, if any.
    pub fn close(&mut self) {
        if let Err(error) = self.pipeline.shutdown() {
            error_line(&error.to_string());
        }
    }
}

impl eframe::App for LensApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.tick(ui);
    }

    fn on_exit(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::spawn_pipeline;
    use lens_pipeline::fakes::{FakeClock, FakeInferer, FakeSource, generated_frame};
    use lens_pipeline::{InferError, LazySource, RequestCell, SourceError, Take};
    use std::sync::Arc;
    use std::time::Duration;

    const LIMIT: Duration = Duration::from_secs(5);

    fn app(frames: usize) -> LensApp {
        let clock = Arc::new(FakeClock::new(0));
        let engine = FakeInferer::repeating(r#"{"scene":{}}"#, Arc::clone(&clock), 5);
        let items = (1..=frames as u64)
            .map(|id| Ok(Some(generated_frame(id, 8, 6))))
            .collect();
        let pipeline = spawn_pipeline(
            FakeSource::new(items),
            move || Ok(engine),
            RequestCell::default(),
            clock,
        );
        LensApp::new(pipeline, None)
    }

    /// Run one headless tick and return the strings that it drew.
    fn run_tick(app: &mut LensApp) -> Vec<String> {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.tick(ui));
        output.textures_delta.clear();
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_tick_shows_the_result_that_the_worker_made() {
        let mut app = app(1);
        // Wait for the worker. Put the result back for the tick to take.
        let Take::Value(detection) = app.pipeline.results().take_timeout(LIMIT) else {
            panic!("no result in time");
        };
        assert_eq!(detection.frame_id, 1);
        app.pipeline.results().put(detection);
        let after = run_tick(&mut app);
        assert!(
            after.iter().any(|text| text.starts_with("result age")),
            "{after:?}"
        );
        app.close();
    }

    #[test]
    fn a_source_error_shows_in_the_status_line_and_the_window_stays_open() {
        let pipeline = spawn_pipeline(
            LazySource::new(|| -> Result<FakeSource, _> { Err(SourceError::AuthRejected) }),
            || Ok(FakeInferer::repeating("{}", Arc::new(FakeClock::new(0)), 5)),
            RequestCell::default(),
            Arc::new(FakeClock::new(0)),
        );
        let mut app = LensApp::new(pipeline, None);
        assert!(app.pipeline.wait_source_error(LIMIT).is_some());
        let texts = run_tick(&mut app);
        assert!(
            texts.contains(&"error: source rejected the login".to_owned()),
            "{texts:?}"
        );
    }

    #[test]
    fn close_joins_the_threads_and_can_run_twice() {
        let mut app = app(0);
        app.close();
        app.close();
        assert_eq!(app.pipeline.stats(), lens_pipeline::Stats::default());
    }

    #[test]
    fn a_worker_error_at_close_keeps_the_startup_error_in_the_window() {
        let pipeline = spawn_pipeline::<_, FakeInferer, _>(
            FakeSource::new(vec![]),
            || Err(InferError::NotReady),
            RequestCell::default(),
            Arc::new(FakeClock::new(0)),
        );
        let mut app = LensApp::new(pipeline, Some("telemetry is on".to_owned()));
        app.close();
        let texts = run_tick(&mut app);
        assert!(
            texts.contains(&"error: telemetry is on".to_owned()),
            "{texts:?}"
        );
    }

    #[test]
    fn the_app_sends_the_first_request_of_the_panel_to_the_worker() {
        let app = app(0);
        assert_ne!(app.pipeline.request().get().options.to_json(), "{}");
    }
}
