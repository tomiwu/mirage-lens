//! The decisions of the `bench` command: load, run, render. The caller gives the model.

use std::sync::Arc;

use lens_pipeline::fakes::{FakeClock, FakeInferer};
use lens_pipeline::{Clock, Inferer};

use crate::args::{BenchArgs, Format};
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Command;
    use crate::args::parse_args;
    use std::path::Path;

    fn bench_args(line: &str) -> BenchArgs {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        match parse_args(&args).unwrap().command {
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
        let dir =
            std::env::temp_dir().join(format!("mirage-lens-cmd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.png", "b.png"] {
            image::RgbImage::from_pixel(4, 3, image::Rgb([9, 8, 7]))
                .save(Path::new(&dir).join(name))
                .unwrap();
        }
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
        assert!(!text.contains("mirage-lens-cmd"), "{text}");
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
