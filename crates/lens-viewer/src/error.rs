//! The error type of the viewer.

use lens_core::config::ConfigError;
use lens_pipeline::WorkerError;

use crate::args::ArgsError;

/// Error of the viewer program.
#[derive(Debug, thiserror::Error)]
pub enum ViewerError {
    /// The command line is wrong.
    #[error("{0}")]
    Args(#[from] ArgsError),
    /// The config file is wrong or missing.
    #[error("config: {0}")]
    Config(#[from] ConfigError),
    /// The program has no real engine inside.
    #[error(
        "built without the engine feature: build with `--features engine` or use scripts/run.sh"
    )]
    NoEngine,
    /// The live RTSP source is not part of this build yet.
    #[error("the live RTSP source is not available in this build")]
    LiveSourceMissing,
    /// The source thread panicked.
    #[error("the source thread panicked")]
    SourcePanicked,
    /// The worker failed.
    #[error("{0}")]
    Worker(#[from] WorkerError),
    /// The window failed.
    #[error("window: {0}")]
    Window(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_clear() {
        let cases = [
            (
                ViewerError::NoEngine,
                "built without the engine feature: build with `--features engine` or use scripts/run.sh",
            ),
            (
                ViewerError::LiveSourceMissing,
                "the live RTSP source is not available in this build",
            ),
            (ViewerError::SourcePanicked, "the source thread panicked"),
            (
                ViewerError::Window("no display".into()),
                "window: no display",
            ),
            (
                ViewerError::Worker(WorkerError::Panicked),
                "the worker thread panicked",
            ),
            (
                ViewerError::Args(ArgsError::Unknown("--x".into())),
                "unknown argument: --x",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }
}
