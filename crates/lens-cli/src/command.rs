//! The decisions of the `bench` command: load, run, render. The caller gives the model.

use std::sync::Arc;

use lens_pipeline::fakes::{FakeClock, FakeInferer};
use lens_pipeline::{Clock, Inferer};

use crate::args::{BenchArgs, Cli, Command, Format};
use crate::bench::{BenchPlan, run_bench};
use crate::error::CliError;
use crate::frames::load_frames;
use crate::report::{BenchReport, HostInfo, render_json, render_table};

/// The time that each run of the fake model takes, in milliseconds.
pub const FAKE_MS_PER_RUN: u64 = 5;

/// The raw output of the fake model.
const FAKE_RAW: &str = r#"{"scene":{}}"#;

/// The text of the CPU brand, from the output of the system. Empty text gives `unknown`.
pub fn cpu_brand_text(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw).trim().to_owned();
    if text.is_empty() {
        return "unknown".to_owned();
    }
    text
}

/// The bench plan that the arguments ask for.
pub fn plan_of(args: &BenchArgs) -> BenchPlan {
    BenchPlan {
        runs: args.runs,
        warmup: args.warmup,
        duration_secs: args.duration_secs,
    }
}

/// Render the report in the format that the user chose.
pub fn render(report: &BenchReport, host: &HostInfo, format: Format) -> String {
    match format {
        Format::Json => render_json(report, host),
        Format::Table => render_table(report, host),
    }
}

/// Load the images, time the model on them and render the report.
pub fn bench_command(
    args: &BenchArgs,
    inferer: &mut impl Inferer,
    clock: &impl Clock,
    host: &HostInfo,
) -> Result<String, CliError> {
    let frames = load_frames(&args.images)?;
    let report = run_bench(inferer, &frames, args.preset, &plan_of(args), clock);
    Ok(render(&report, host, args.format))
}

/// Run the bench with a fake model on a fake clock. It needs no engine, no weights and no sleep.
pub fn fake_bench(args: &BenchArgs, host: &HostInfo) -> Result<String, CliError> {
    let clock = Arc::new(FakeClock::new(0));
    let mut model = FakeInferer::repeating(FAKE_RAW, Arc::clone(&clock), FAKE_MS_PER_RUN);
    bench_command(args, &mut model, &*clock, host)
}

/// Run the fake bench for `--fake`. Else call `real`, which loads the engine.
pub fn bench_or_fake<E: From<CliError>>(
    args: &BenchArgs,
    host: &HostInfo,
    real: impl FnOnce() -> Result<String, E>,
) -> Result<String, E> {
    if args.fake {
        return fake_bench(args, host).map_err(E::from);
    }
    real()
}

/// Call the handler of the command: `view` without a subcommand, else `bench` or `probe`.
pub fn route<T>(
    cli: &Cli,
    view: impl FnOnce(&Cli) -> T,
    bench: impl FnOnce(&BenchArgs) -> T,
    probe: impl FnOnce(&Cli) -> T,
) -> T {
    match &cli.command {
        None => view(cli),
        Some(Command::Bench(args)) => bench(args),
        Some(Command::ProbeRtsp) => probe(cli),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::parse_args;
    use crate::frames::tests::{temp_dir, write_png};

    fn cli(line: &str) -> Cli {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse_args(&args).unwrap()
    }

    fn bench_args(line: &str) -> BenchArgs {
        match cli(line).command {
            Some(Command::Bench(bench)) => bench,
            other => panic!("not a bench command: {other:?}"),
        }
    }

    fn host() -> HostInfo {
        HostInfo {
            os: "macos".into(),
            cpu: "Test CPU".into(),
        }
    }

    /// A folder with two generated PNG files.
    fn image_dir(tag: &str) -> std::path::PathBuf {
        let dir = temp_dir(tag);
        write_png(&dir.join("a.png"));
        write_png(&dir.join("b.png"));
        dir
    }

    #[test]
    fn the_cpu_brand_is_trimmed_and_never_empty() {
        assert_eq!(cpu_brand_text(b"Apple M1\n"), "Apple M1");
        assert_eq!(cpu_brand_text(b" \n"), "unknown");
        assert_eq!(cpu_brand_text(b""), "unknown");
    }

    #[test]
    fn the_plan_copies_the_arguments() {
        let args =
            bench_args("bench --images d --preset fast --runs 4 --warmup 2 --duration-secs 9");
        assert_eq!(
            plan_of(&args),
            BenchPlan {
                runs: 4,
                warmup: 2,
                duration_secs: Some(9)
            }
        );
    }

    #[test]
    fn a_fake_bench_prints_a_table_without_an_engine() {
        let dir = image_dir("table");
        let line = format!(
            "bench --images {} --preset fast --runs 2 --warmup 1 --fake",
            dir.display()
        );
        let text = fake_bench(&bench_args(&line), &host()).unwrap();
        assert!(text.starts_with("mirage-lens bench on macos (Test CPU)\npreset fast, 2 images, 2 passes, 1 warmup, 0 errors\n"), "{text}");
        assert!(
            text.contains("overall         4       5.0       5.0       5.0       5.0       5.0\n"),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_fake_bench_prints_json_with_a_timeline_for_a_duration() {
        let dir = image_dir("json");
        let line = format!(
            "bench --images {} --preset full --runs 1 --duration-secs 1 --format json --fake",
            dir.display()
        );
        let text = fake_bench(&bench_args(&line), &host()).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["report"]["preset"], "full");
        assert_eq!(json["report"]["passes"], 100);
        assert_eq!(json["report"]["timeline"][0]["median_ms"], 5.0);
        assert!(!text.contains("mirage-lens-cli"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn route_calls_the_handler_of_the_command() {
        let cases = [
            ("", "view"),
            ("--demo", "view"),
            ("bench --images d --preset fast --runs 1", "bench d"),
            ("probe-rtsp --config c.toml", r#"probe Some("c.toml")"#),
        ];
        for (line, expected) in cases {
            let called = route(
                &cli(line),
                |_| "view".to_owned(),
                |args| format!("bench {}", args.images.display()),
                |cli| format!("probe {:?}", cli.config),
            );
            assert_eq!(called, expected, "{line}");
        }
    }

    #[test]
    fn bench_or_fake_calls_the_real_model_only_without_fake() {
        let dir = image_dir("route");
        let line = format!("bench --images {} --preset fast --runs 1", dir.display());
        let real = || Ok::<_, CliError>("real".to_owned());
        assert_eq!(
            bench_or_fake(&bench_args(&line), &host(), real).unwrap(),
            "real"
        );
        let fake = bench_or_fake(&bench_args(&format!("{line} --fake")), &host(), real).unwrap();
        assert!(fake.starts_with("mirage-lens bench on macos"), "{fake}");
        let missing = bench_args("bench --images /nonexistent/x --preset fast --runs 1 --fake");
        assert!(matches!(
            bench_or_fake(&missing, &host(), real),
            Err(CliError::Folder(_))
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let args =
            bench_args("bench --images /nonexistent/mirage-lens --preset fast --runs 1 --fake");
        assert!(matches!(
            fake_bench(&args, &host()),
            Err(CliError::Folder(_))
        ));
    }
}
