//! The native window. This is the edge: it holds no logic.

use crate::app::LensApp;
use crate::error::ViewerError;
use crate::pipeline::Pipeline;

/// Title of the window.
pub const TITLE: &str = "mirage-lens";

/// Size of the window at the start, in points.
const SIZE: [f32; 2] = [1280.0, 760.0];

/// Open the window and run it until the user closes it.
///
/// `eframe` calls `LensApp::on_exit` at the close. That stops and joins both threads.
pub fn open_window(pipeline: Pipeline, startup_error: Option<String>) -> Result<(), ViewerError> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(TITLE)
            .with_inner_size(SIZE),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        TITLE,
        options,
        Box::new(move |_cc| Ok(Box::new(LensApp::new(pipeline, startup_error)))),
    )
    .map_err(|error| ViewerError::Window(error.to_string()))
}
