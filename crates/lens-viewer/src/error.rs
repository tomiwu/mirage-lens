//! The error type of the viewer.

use lens_cli::{ArgsError, CliError};
use lens_core::config::ConfigError;
use lens_pipeline::{InferError, SourceError, WorkerError};

/// Error of the viewer program.
#[derive(Debug, thiserror::Error)]
pub enum ViewerError {
    /// The command line is wrong.
    #[error("{0}")]
    Args(#[from] ArgsError),
    /// The bench cannot read its images.
    #[error("{0}")]
    Cli(#[from] CliError),
    /// The engine failed to load.
    #[error("{0}")]
    Engine(#[from] InferError),
    /// The telemetry check failed.
    #[error("{0}")]
    Telemetry(String),
    /// The camera probe failed. The text holds no credential.
    #[error("camera: {0}")]
    Source(#[from] SourceError),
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
                ViewerError::Telemetry("telemetry is on".into()),
                "telemetry is on",
            ),
            (
                ViewerError::Engine(InferError::NotReady),
                "engine not ready",
            ),
            (
                ViewerError::Source(SourceError::AuthRejected),
                "camera: source rejected the login",
            ),
            (
                ViewerError::Cli(CliError::NoImages),
                "the images folder holds no PNG or JPEG file",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }
}
