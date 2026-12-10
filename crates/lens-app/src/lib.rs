//! App state of mirage-lens: the task panel model, the panel and the request sink.
//!
//! This crate has no window code. It uses `egui` only to draw the side panel. Tests run the
//! panel headless.

pub mod draw;
pub mod model;
pub mod panel;
pub mod sink;

pub use draw::DrawToggles;
pub use model::{FormField, PanelModel};
pub use panel::show_task_panel;
pub use sink::RequestSink;
