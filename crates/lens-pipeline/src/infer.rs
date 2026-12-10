//! The `Inferer` trait, the `Detection` result and the shared task request.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use lens_core::output::Output;
use lens_core::task::TaskRequest;

use crate::frame::Frame;

/// Error from the model engine.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InferError {
    /// The engine failed. The text says why.
    #[error("engine error: {0}")]
    Engine(String),
    /// The engine is not ready to run.
    #[error("engine not ready")]
    NotReady,
}

/// A model that turns one frame and one task request into raw Mirage JSON.
///
/// The trait has no `Send` bound. The worker makes the value on its own thread. The value never
/// moves to another thread.
pub trait Inferer {
    /// Run the model on `frame`. Return the raw JSON text of the model.
    fn infer(&mut self, frame: &Frame, request: &TaskRequest) -> Result<String, InferError>;
}

/// The result of one model run, with its timing.
#[derive(Debug, Clone, PartialEq)]
pub struct Detection {
    /// Id of the frame that the model saw.
    pub frame_id: u64,
    /// Capture time of that frame in milliseconds.
    pub frame_captured_ms: u64,
    /// Time at the start of the run in milliseconds.
    pub started_ms: u64,
    /// Time at the end of the run in milliseconds.
    pub finished_ms: u64,
    /// The request that the run used.
    pub request: TaskRequest,
    /// The parsed output, or the text of the engine error or parse error.
    pub output: Result<Output, String>,
}

impl Detection {
    /// Duration of the model run in milliseconds.
    pub fn inference_ms(&self) -> u64 {
        self.finished_ms.saturating_sub(self.started_ms)
    }

    /// Time from the capture of the frame to `now_ms`, in milliseconds.
    pub fn age_ms(&self, now_ms: u64) -> u64 {
        now_ms.saturating_sub(self.frame_captured_ms)
    }
}

/// A task request that the UI changes and the worker reads before each run.
///
/// Clones share the same request. A change applies to the next run.
#[derive(Debug, Clone, Default)]
pub struct RequestCell {
    inner: Arc<Mutex<TaskRequest>>,
}

impl RequestCell {
    /// Make a cell that holds `request`.
    pub fn new(request: TaskRequest) -> Self {
        Self {
            inner: Arc::new(Mutex::new(request)),
        }
    }

    fn guard(&self) -> MutexGuard<'_, TaskRequest> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Replace the request.
    pub fn set(&self, request: TaskRequest) {
        *self.guard() = request;
    }

    /// Copy the current request.
    pub fn get(&self) -> TaskRequest {
        self.guard().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::{Form, TaskOptions};

    fn detection(captured: u64, started: u64, finished: u64) -> Detection {
        Detection {
            frame_id: 1,
            frame_captured_ms: captured,
            started_ms: started,
            finished_ms: finished,
            request: TaskRequest::default(),
            output: Err("none".to_string()),
        }
    }

    #[test]
    fn inference_ms_is_finish_minus_start() {
        assert_eq!(detection(0, 10, 25).inference_ms(), 15);
        assert_eq!(detection(0, 30, 20).inference_ms(), 0);
    }

    #[test]
    fn age_ms_counts_from_capture() {
        assert_eq!(detection(100, 110, 120).age_ms(150), 50);
        assert_eq!(detection(100, 110, 120).age_ms(90), 0);
    }

    #[test]
    fn request_cell_shares_changes_between_clones() {
        let cell = RequestCell::default();
        let other = cell.clone();
        assert_eq!(cell.get(), TaskRequest::default());
        let request = TaskRequest {
            options: TaskOptions::new(),
            form: Some(Form::new().choice("sign", ["stop", "yield"])),
        };
        other.set(request.clone());
        assert_eq!(cell.get(), request);
        assert_eq!(RequestCell::new(request.clone()).get(), request);
    }

    #[test]
    fn request_cell_survives_a_poisoned_lock() {
        let cell = RequestCell::default();
        let clone = cell.clone();
        let panicked = std::thread::spawn(move || {
            let _guard = clone.guard();
            std::panic::resume_unwind(Box::new("poison"));
        })
        .join();
        assert!(panicked.is_err());
        assert_eq!(cell.get(), TaskRequest::default());
    }

    #[test]
    fn infer_errors_have_readable_text() {
        assert_eq!(
            InferError::Engine("boom".to_string()).to_string(),
            "engine error: boom"
        );
        assert_eq!(InferError::NotReady.to_string(), "engine not ready");
    }
}
