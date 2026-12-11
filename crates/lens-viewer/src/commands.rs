//! The subcommands: `bench` and `probe-rtsp`. The decisions are in `lens-cli`.

use lens_cli::render_probe;
use lens_cli::{BenchArgs, Cli, Command, HostInfo, bench_command, cpu_brand_text, fake_bench};
use lens_core::config::Config;
use lens_pipeline::{InferError, Inferer, SystemClock};
use lens_rtsp::StreamInfo;

use crate::error::ViewerError;
use crate::{engine, load_config, view};

/// The host data that the bench report holds: the OS name and the CPU brand string.
pub fn host_info() -> HostInfo {
    let raw = std::process::Command::new("sysctl")
        .args(["-n", "machdep.cpu.brand_string"])
        .output()
        .map(|output| output.stdout)
        .unwrap_or_default();
    HostInfo {
        os: std::env::consts::OS.to_owned(),
        cpu: cpu_brand_text(&raw),
    }
}

/// Fail when the check of telemetry is on and the environment lets telemetry on.
pub fn telemetry_guard(
    enabled: bool,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<(), ViewerError> {
    match engine::telemetry_error(enabled, lookup) {
        Some(text) => Err(ViewerError::Telemetry(text)),
        None => Ok(()),
    }
}

/// Load the model with `load` and run the bench on it, on the calling thread.
pub fn bench_with<I: Inferer>(
    load: impl FnOnce() -> Result<I, InferError>,
    args: &BenchArgs,
    host: &HostInfo,
) -> Result<String, ViewerError> {
    load().map_err(ViewerError::from).and_then(|mut inferer| {
        bench_command(args, &mut inferer, &SystemClock::new(), host).map_err(ViewerError::from)
    })
}

/// Run the bench and return its text. `--fake` needs no engine.
pub fn bench_text(args: &BenchArgs, host: &HostInfo) -> Result<String, ViewerError> {
    if args.fake {
        return fake_bench(args, host).map_err(ViewerError::from);
    }
    telemetry_guard(cfg!(feature = "engine"), |name| std::env::var(name).ok())?;
    engine::factory().and_then(|load| bench_with(load, args, host))
}

/// Ask the camera for its stream info. The RTSP source (issue #12) is not part of this build yet.
fn probe_stream(_config: &Config) -> Result<StreamInfo, ViewerError> {
    Err(ViewerError::LiveSourceMissing)
}

/// Read the config and print the stream info of the camera.
pub fn probe_text(cli: &Cli) -> Result<String, ViewerError> {
    load_config(cli)
        .and_then(|config| probe_stream(&config))
        .map(|info| render_probe(&info))
}

/// Run the command of the command line. `out` prints the text of a command.
pub fn dispatch(cli: &Cli, out: &impl Fn(&str)) -> Result<(), ViewerError> {
    match &cli.command {
        None => view(cli),
        Some(Command::Bench(args)) => bench_text(args, &host_info()).map(|text| out(&text)),
        Some(Command::ProbeRtsp) => probe_text(cli).map(|text| out(&text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_cli::parse_args;
    use lens_pipeline::fakes::{FakeClock, FakeInferer};
    use std::cell::RefCell;
    use std::sync::Arc;

    fn cli(line: &str) -> Cli {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse_args(&args).unwrap()
    }

    fn bench_args(dir: &std::path::Path, extra: &str) -> BenchArgs {
        match cli(&format!(
            "bench --images {} --preset fast --runs 1 {extra}",
            dir.display()
        ))
        .command
        {
            Some(Command::Bench(args)) => args,
            other => panic!("not a bench command: {other:?}"),
        }
    }

    fn image_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mirage-lens-viewer-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        image::RgbImage::from_pixel(4, 3, image::Rgb([1, 2, 3]))
            .save(dir.join("a.png"))
            .unwrap();
        dir
    }

    fn host() -> HostInfo {
        HostInfo {
            os: "test-os".into(),
            cpu: "test-cpu".into(),
        }
    }

    #[test]
    fn host_info_names_the_os() {
        let host = host_info();
        assert_eq!(host.os, std::env::consts::OS);
        assert_ne!(host.cpu, "");
    }

    #[test]
    fn the_guard_fails_only_when_the_check_is_on_and_telemetry_is_on() {
        let on = |_: &str| Some("1".to_owned());
        assert!(telemetry_guard(false, on).is_ok());
        let off = |name: &str| Some(if name == "CACTUS_TELEMETRY" { "0" } else { "1" }.to_owned());
        assert!(telemetry_guard(true, off).is_ok());
        let error = telemetry_guard(true, on).unwrap_err();
        assert!(matches!(error, ViewerError::Telemetry(_)), "{error}");
    }

    #[test]
    fn bench_with_runs_the_loaded_model_or_reports_the_load_error() {
        let dir = image_dir("with");
        let clock = Arc::new(FakeClock::new(0));
        let load = || Ok(FakeInferer::repeating("{}", clock, 1));
        let text = bench_with(load, &bench_args(&dir, ""), &host()).unwrap();
        assert!(text.contains("preset fast, 1 images, 1 passes"), "{text}");
        let fail = || Err::<FakeInferer, _>(InferError::NotReady);
        let error = bench_with(fail, &bench_args(&dir, ""), &host()).unwrap_err();
        assert!(
            matches!(error, ViewerError::Engine(InferError::NotReady)),
            "{error}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bench_text_with_fake_needs_no_engine() {
        let dir = image_dir("fake");
        let text = bench_text(&bench_args(&dir, "--fake --format json"), &host()).unwrap();
        assert!(text.contains("\"os\": \"test-os\""), "{text}");
        let missing = bench_args(&dir.join("none"), "--fake");
        assert!(matches!(
            bench_text(&missing, &host()),
            Err(ViewerError::Cli(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(not(feature = "engine"))]
    #[test]
    fn bench_text_without_fake_says_when_the_engine_is_missing() {
        let dir = image_dir("real");
        let error = bench_text(&bench_args(&dir, ""), &host()).unwrap_err();
        assert!(matches!(error, ViewerError::NoEngine), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn probe_needs_a_config_and_a_source() {
        let error = probe_text(&cli("probe-rtsp --config /nonexistent/lens.toml")).unwrap_err();
        assert!(matches!(error, ViewerError::Config(_)), "{error}");
        let config = Config::from_toml("[camera]\nurl = \"rtsp://192.0.2.10:554/cam\"\n").unwrap();
        assert!(matches!(
            probe_stream(&config),
            Err(ViewerError::LiveSourceMissing)
        ));
    }

    #[test]
    fn dispatch_routes_each_command() {
        let dir = image_dir("dispatch");
        let printed = RefCell::new(Vec::new());
        let out = |text: &str| printed.borrow_mut().push(text.to_owned());
        let line = format!(
            "bench --images {} --preset fast --runs 1 --fake",
            dir.display()
        );
        assert!(dispatch(&cli(&line), &out).is_ok());
        assert_eq!(printed.borrow().len(), 1);
        let probe = dispatch(&cli("probe-rtsp --config /nonexistent/lens.toml"), &out);
        assert!(matches!(probe, Err(ViewerError::Config(_))));
        let view = dispatch(&cli("--config /nonexistent/lens.toml"), &out);
        assert!(matches!(view, Err(ViewerError::Config(_))));
        assert_eq!(printed.borrow().len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
