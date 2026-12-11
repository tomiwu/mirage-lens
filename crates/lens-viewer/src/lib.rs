//! The mirage-lens window: it wires the config, the source, the worker and the UI.
//!
//! This crate is thin. Pure logic lives in `lens-core`, `lens-pipeline`, `lens-app` and
//! `lens-cli`.

pub mod app;
pub mod commands;
pub mod engine;
pub mod error;
pub mod output;
pub mod pipeline;
pub mod window;

use std::path::Path;
use std::sync::Arc;

use lens_cli::{Cli, config_path, parse_args};
use lens_core::config::{Config, file_mode_warning};
use lens_pipeline::{SleepPause, SystemClock};

pub use error::ViewerError;
use output::{error_line, text_out};
use pipeline::{Pipeline, start_demo, start_pipeline};

/// The warning about the mode of the config file, if the file is open to others.
fn config_warning(path: &Path) -> Option<String> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .ok()
        .and_then(|meta| file_mode_warning(meta.permissions().mode()))
}

/// Read the config file that the command line names.
pub(crate) fn load_config(cli: &Cli) -> Result<Config, ViewerError> {
    let path = config_path(cli.config.as_deref(), std::env::var("LENS_CONFIG").ok());
    if let Some(text) = config_warning(&path) {
        error_line(&text);
    }
    Ok(Config::load(&path)?)
}

/// Run the viewer: start the threads, open the window.
pub(crate) fn view(cli: &Cli) -> Result<(), ViewerError> {
    let demo = || start_demo(Arc::new(SystemClock::new()), Arc::new(SleepPause));
    view_with(cli, demo, window::open_window)
}

/// For `--demo`, open the window on the pipeline that `demo` starts. Else read the config and
/// start the live pipeline. `open` shows the window.
fn view_with(
    cli: &Cli,
    demo: impl FnOnce() -> Pipeline,
    open: impl FnOnce(Pipeline, Option<String>) -> Result<(), ViewerError>,
) -> Result<(), ViewerError> {
    if cli.demo {
        return open(demo(), None);
    }
    load_config(cli).and_then(|config| launch(&config, open))
}

/// Run the command line: the viewer, or a subcommand.
pub fn run(args: &[String]) -> Result<(), ViewerError> {
    commands::dispatch(&parse_args(args)?, &text_out)
}

/// Start the pipeline and open the window. The check of telemetry runs only with the engine.
fn launch(
    config: &Config,
    open: impl FnOnce(Pipeline, Option<String>) -> Result<(), ViewerError>,
) -> Result<(), ViewerError> {
    let startup_error =
        engine::telemetry_error(cfg!(feature = "engine"), |name| std::env::var(name).ok());
    start_pipeline(config).and_then(|pipeline| open(pipeline, startup_error))
}

/// Run the command line and turn the result into an exit status. Print the error, if any.
pub fn main_status(args: &[String]) -> u8 {
    status_of(run(args))
}

/// The exit status of a result. `--help` and `--version` are not failures: they print to the
/// output stream and give status 0.
fn status_of(result: Result<(), ViewerError>) -> u8 {
    match result {
        Ok(()) => 0,
        Err(ViewerError::Args(error)) if !error.use_stderr() => {
            text_out(&error.to_string());
            0
        }
        Err(error) => {
            error_line(&error.to_string());
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cli(line: &str) -> Cli {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse_args(&args).unwrap()
    }

    #[test]
    fn status_is_zero_for_ok_and_one_for_an_error() {
        assert_eq!(status_of(Ok(())), 0);
        assert_eq!(status_of(Err(ViewerError::NoEngine)), 1);
    }

    #[test]
    fn status_is_zero_for_help_and_one_for_a_bad_command_line() {
        let help = parse_args(&["--help".to_owned()]).unwrap_err();
        assert_eq!(status_of(Err(ViewerError::Args(help))), 0);
        let bad = parse_args(&["--bogus".to_owned()]).unwrap_err();
        assert_eq!(status_of(Err(ViewerError::Args(bad))), 1);
    }

    #[test]
    fn run_rejects_a_bad_command_line() {
        let error = run(&["--bogus".to_owned()]).unwrap_err();
        assert!(matches!(error, ViewerError::Args(_)));
    }

    #[test]
    fn load_config_reports_a_missing_config_file() {
        let error = load_config(&cli("--config /nonexistent/lens.toml")).unwrap_err();
        assert!(matches!(error, ViewerError::Config(_)), "{error}");
    }

    #[test]
    fn demo_mode_starts_the_fake_pipeline_without_a_config() {
        use lens_pipeline::Take;
        use lens_pipeline::fakes::FakeClock;
        use std::time::Duration;
        let demo = || {
            let clock = Arc::new(FakeClock::new(0));
            start_demo(Arc::clone(&clock), clock)
        };
        let open = |mut pipeline: Pipeline, startup_error: Option<String>| {
            assert_eq!(startup_error, None);
            let result = pipeline.results().take_timeout(Duration::from_secs(5));
            assert!(matches!(result, Take::Value(_)));
            pipeline.shutdown()
        };
        // The config path does not exist. The demo must not read it.
        let cli = cli("--demo --config /nonexistent/lens.toml");
        assert!(view_with(&cli, demo, open).is_ok());
    }

    #[test]
    fn live_mode_reads_the_config_and_needs_the_engine() {
        let demo = || -> Pipeline { unreachable!("not the demo") };
        let open = |_: Pipeline, _: Option<String>| Ok(());
        let missing = cli("--config /nonexistent/lens.toml");
        let error = view_with(&missing, demo, open).unwrap_err();
        assert!(matches!(error, ViewerError::Config(_)), "{error}");
    }

    #[test]
    fn launch_opens_nothing_when_the_pipeline_cannot_start() {
        let config = Config::from_toml("[camera]\nurl = \"rtsp://192.0.2.10:554/cam\"\n").unwrap();
        let opened = std::cell::Cell::new(false);
        let open = |_: Pipeline, _: Option<String>| {
            opened.set(true);
            Ok(())
        };
        assert!(launch(&config, open).is_err());
        assert!(!opened.get());
    }

    #[test]
    fn config_warning_is_none_for_a_missing_file() {
        assert_eq!(config_warning(Path::new("/nonexistent/lens.toml")), None);
    }

    #[test]
    fn load_config_loads_a_file_and_warns_when_others_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mirage-lens-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lens.toml");
        std::fs::write(&path, "[camera]\nurl = \"rtsp://192.0.2.10:554/cam\"\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let warning = config_warning(&path).unwrap();
        assert!(warning.contains("chmod 600"), "{warning}");
        assert!(load_config(&cli(&format!("--config {}", path.display()))).is_ok());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(config_warning(&path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
