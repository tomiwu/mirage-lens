//! Frame pipeline of mirage-lens.
//!
//! This crate keeps the video live. A source puts frames in a one-slot channel. The newest
//! frame wins. A slow consumer never makes the video lag. One worker thread runs the model on
//! the newest frame and publishes the newest result.

pub mod clock;
pub mod demo;
pub mod fakes;
pub mod frame;
pub mod infer;
pub mod latest;
pub mod lazy;
pub mod source;
pub mod worker;

pub use clock::{Clock, Pause, SleepPause, SystemClock};
pub use frame::{Frame, FrameError};
pub use infer::{Detection, InferError, Inferer, RequestCell};
pub use latest::{Latest, Take};
pub use lazy::{LazySource, failure_text};
pub use source::{FrameSource, SourceError, SourceExit, run_source};
pub use worker::{Stats, WorkerError, WorkerHandle, spawn_worker};
