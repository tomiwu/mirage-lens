//! The bench report and its two output formats.

use std::fmt::Write as _;

use serde::Serialize;

use crate::stats::Stats;

/// What the report says about the machine. The caller reads it. The report holds nothing else
/// about the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HostInfo {
    /// Name of the operating system.
    pub os: String,
    /// The brand string of the CPU.
    pub cpu: String,
}

/// The timing of one image over all timed passes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ImageStats {
    /// Frame id of the image. It counts from 1 in the order of the file names.
    pub image: u64,
    /// The timings of this image.
    #[serde(flatten)]
    pub stats: Stats,
}

/// The median time of the runs that started in one second of the timed part.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BucketPoint {
    /// Seconds from the start of the timed part.
    pub second: u64,
    /// The median of the timings that started in this second.
    pub median_ms: f64,
}

/// The result of one bench run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BenchReport {
    /// Name of the preset.
    pub preset: String,
    /// Number of images in the folder.
    pub image_count: usize,
    /// Number of timed passes over all images.
    pub passes: u32,
    /// Number of warmup passes. They are not in the stats.
    pub warmup: u32,
    /// Number of model runs that failed. They are not in the stats.
    pub errors: usize,
    /// The timings of all images together.
    pub overall: Stats,
    /// The timings of each image.
    pub per_image: Vec<ImageStats>,
    /// The median per second for a timed run. Empty without `--duration-secs`.
    pub timeline: Vec<BucketPoint>,
}

/// The JSON document: the host and the report.
#[derive(Serialize)]
struct Document<'a> {
    host: &'a HostInfo,
    report: &'a BenchReport,
}

/// Render the report as pretty JSON. It holds no path and no host data besides `host`.
pub fn render_json(report: &BenchReport, host: &HostInfo) -> String {
    // Plain structs with string keys cannot fail to serialise. A non-finite number gives `null`.
    serde_json::to_string_pretty(&Document { host, report }).unwrap_or_default()
}

/// One table line: a label and the six numbers of a `Stats`.
fn row(label: &str, stats: &Stats) -> String {
    format!(
        "{label:<10} {:>6} {:>9.1} {:>9.1} {:>9.1} {:>9.1} {:>9.1}\n",
        stats.count, stats.min_ms, stats.median_ms, stats.p95_ms, stats.mean_ms, stats.max_ms
    )
}

/// The lines of the timeline, or no line when the list is empty.
fn timeline_lines(points: &[BucketPoint]) -> String {
    if points.is_empty() {
        return String::new();
    }
    let mut text = "\ntimeline (second, median ms)\n".to_owned();
    for point in points {
        let _ = writeln!(text, "{:>10} {:>9.1}", point.second, point.median_ms);
    }
    text
}

/// Render the report as a plain text table. All times are in milliseconds.
pub fn render_table(report: &BenchReport, host: &HostInfo) -> String {
    let mut text = format!(
        "mirage-lens bench on {} ({})\npreset {}, {} images, {} passes, {} warmup, {} errors\n\n",
        host.os,
        host.cpu,
        report.preset,
        report.image_count,
        report.passes,
        report.warmup,
        report.errors
    );
    let _ = writeln!(
        text,
        "{:<10} {:>6} {:>9} {:>9} {:>9} {:>9} {:>9}",
        "scope", "count", "min", "median", "p95", "mean", "max"
    );
    text.push_str(&row("overall", &report.overall));
    for item in &report.per_image {
        text.push_str(&row(&format!("image {}", item.image), &item.stats));
    }
    text.push_str(&timeline_lines(&report.timeline));
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host() -> HostInfo {
        HostInfo {
            os: "macos".into(),
            cpu: "Test CPU".into(),
        }
    }

    /// A report without a timeline. The golden tests in `bench.rs` cover a full report.
    fn report() -> BenchReport {
        BenchReport {
            preset: "fast".into(),
            image_count: 2,
            passes: 2,
            warmup: 1,
            errors: 0,
            overall: Stats::from_timings(&[10, 20, 30, 40]),
            per_image: vec![
                ImageStats {
                    image: 1,
                    stats: Stats::from_timings(&[10, 30]),
                },
                ImageStats {
                    image: 2,
                    stats: Stats::from_timings(&[20, 40]),
                },
            ],
            timeline: Vec::new(),
        }
    }

    #[test]
    fn table_without_a_timeline_has_no_timeline_block() {
        let text = render_table(&report(), &host());
        assert!(!text.contains("timeline"), "{text}");
        assert_eq!(
            text.lines()
                .last()
                .map(|line| line.split_whitespace().next()),
            Some(Some("image")),
            "{text}"
        );
    }

    #[test]
    fn json_without_a_timeline_has_an_empty_list() {
        let text = render_json(&report(), &host());
        assert!(text.contains("\"timeline\": []"), "{text}");
    }
}
