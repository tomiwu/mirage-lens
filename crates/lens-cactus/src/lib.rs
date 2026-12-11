//! Cactus engine adapter of mirage-lens.
//!
//! The default build holds pure helpers only: the telemetry check, the engine file paths and
//! the translation of task JSON into typed engine settings. The real engine sits behind the
//! cargo feature `engine`. The adapter in that feature has no logic. Each decision is a pure
//! function that the default build tests.

// The sink traits consume and return `Self`, like the builders that they wrap.
#![allow(clippy::return_self_not_must_use)]

pub mod answers;
pub mod dispatch;
pub mod form;
pub mod options;
pub mod setup;

#[cfg(feature = "engine")]
mod engine;

#[cfg(feature = "engine")]
pub use engine::CactusInferer;
pub use setup::{EngineFiles, EngineSetupError, telemetry_is_off};
