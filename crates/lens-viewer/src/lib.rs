//! The mirage-lens window: it wires the config, the source, the worker and the UI.
//!
//! This crate is thin. Pure logic lives in `lens-core`, `lens-pipeline` and `lens-app`.

pub mod app;
pub mod args;
pub mod engine;
pub mod error;
pub mod output;
pub mod pipeline;
pub mod window;

use std::path::Path;

use lens_core::config::{Config, file_mode_warning};

pub use error::ViewerError;
use output::error_line;
use pipeline::{Mode, start_pipeline};

/// The warning about the mode of the config file, if the file is open to others.
fn config_warning(path: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| file_mode_warning(meta.permissions().mode()))
}

/// Read the command line and the config file.
fn prepare(args: &[String]) -> Result<Config, ViewerError> {
    let args = args::parse_args(args, std::env::var("LENS_CONFIG").ok())?;
    if let Some(text) = config_warning(&args.config) {
        error_line(&text);
    }
    Ok(Config::load(&args.config)?)
}

/// Run the viewer: read the config, start the threads, open the window.
pub fn run(args: &[String]) -> Result<(), ViewerError> {
    prepare(args).and_then(|config| launch(&config))
}

/// Start the pipeline and open the window. The check of telemetry runs only with the engine.
fn launch(config: &Config) -> Result<(), ViewerError> {
    let startup_error =
        engine::telemetry_error(cfg!(feature = "engine"), |name| std::env::var(name).ok());
    start_pipeline(config, Mode::Live)
        .and_then(|pipeline| window::open_window(pipeline, startup_error))
}

/// Run the viewer and turn the result into an exit status. Print the error, if any.
pub fn main_status(args: &[String]) -> u8 {
    status_of(run(args))
}

fn status_of(result: Result<(), ViewerError>) -> u8 {
    match result {
        Ok(()) => 0,
        Err(error) => {
            error_line(&error.to_string());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_is_zero_for_ok_and_one_for_an_error() {
        assert_eq!(status_of(Ok(())), 0);
        assert_eq!(status_of(Err(ViewerError::NoEngine)), 1);
    }

    #[test]
    fn prepare_rejects_a_bad_command_line() {
        let args = vec!["--bogus".to_owned()];
        assert!(matches!(prepare(&args), Err(ViewerError::Args(_))));
    }

    #[test]
    fn prepare_reports_a_missing_config_file() {
        let args = vec!["--config".to_owned(), "/nonexistent/lens.toml".to_owned()];
        let Err(error) = prepare(&args) else {
            panic!("expected an error");
        };
        assert!(matches!(error, ViewerError::Config(_)), "{error}");
    }

    #[test]
    fn config_warning_is_none_for_a_missing_file() {
        assert_eq!(config_warning(Path::new("/nonexistent/lens.toml")), None);
    }

    #[test]
    fn prepare_loads_a_config_file_and_warns_when_others_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mirage-lens-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lens.toml");
        std::fs::write(&path, "[camera]\nurl = \"rtsp://192.0.2.10:554/cam\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let warning = config_warning(&path).unwrap();
        assert!(warning.contains("chmod 600"), "{warning}");
        let args = vec!["--config".to_owned(), path.display().to_string()];
        assert!(prepare(&args).is_ok());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(config_warning(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
