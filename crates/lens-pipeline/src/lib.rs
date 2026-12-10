//! Frame pipeline of mirage-lens.
//!
//! This crate keeps the video live. A source puts frames in a one-slot channel. The newest
//! frame wins. A slow consumer never makes the video lag.

pub mod clock;
pub mod fakes;
pub mod frame;
pub mod latest;
pub mod source;

pub use clock::{Clock, SystemClock};
pub use frame::{Frame, FrameError};
pub use latest::{Latest, Take};
pub use source::{FrameSource, SourceError, SourceExit, run_source};
