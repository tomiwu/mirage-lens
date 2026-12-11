//! App state of mirage-lens: the task panel model, the panel and the request sink.
//!
//! This crate has no window code. It uses `egui` to draw the side panel, the overlay and the
//! video area. Tests run them headless.

pub mod draw;
pub mod model;
pub mod paint;
pub mod panel;
pub mod sink;
pub mod status;
pub mod tick;
pub mod video;

#[cfg(test)]
mod testing;

pub use draw::DrawToggles;
pub use model::{FormField, PanelModel};
pub use paint::{paint_notes, paint_overlay};
pub use panel::show_task_panel;
pub use sink::RequestSink;
pub use status::status_line;
pub use tick::{FrameTickInput, ViewState, frame_tick};
pub use video::{upload_frame, video_ui};
