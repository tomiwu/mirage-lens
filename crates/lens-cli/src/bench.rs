//! The bench loop. It is generic over the model and the clock, so tests use fakes.

use std::collections::BTreeMap;

use lens_core::task::{TaskOptions, TaskRequest};
use lens_pipeline::{Clock, Frame, Inferer};

use crate::args::PresetArg;
use crate::report::{BenchReport, BucketPoint, ImageStats};
use crate::stats::Stats;

/// How many passes the bench makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BenchPlan {
    /// Timed passes over all images.
    pub runs: u32,
    /// Passes before the timed part. They are not counted.
    pub warmup: u32,
    /// Keep making timed passes until the timed part is this many seconds long.
    pub duration_secs: Option<u64>,
}

/// One timed model run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sample {
    /// Index of the image in the list of frames.
    image: usize,
    /// Start of the run in milliseconds from the start of the timed part.
    offset_ms: u64,
    /// Duration of the run in milliseconds.
    ms: u64,
    /// False when the model returned an error.
    ok: bool,
}

/// True when the timed part needs one more pass.
///
/// The planned passes come first. After them, only the duration decides.
fn keep_going(plan: &BenchPlan, passes: u32, elapsed_ms: u64) -> bool {
    passes < plan.runs
        || plan
            .duration_secs
            .is_some_and(|secs| elapsed_ms < secs.saturating_mul(1000))
}

/// Run the model once on each frame and time each run. `origin_ms` is the start of the timed
/// part.
fn pass(
    inferer: &mut impl Inferer,
    frames: &[Frame],
    request: &TaskRequest,
    clock: &impl Clock,
    origin_ms: u64,
) -> Vec<Sample> {
    frames
        .iter()
        .enumerate()
        .map(|(image, frame)| {
            let started = clock.now_ms();
            let ok = inferer.infer(frame, request).is_ok();
            Sample {
                image,
                offset_ms: started.saturating_sub(origin_ms),
                ms: clock.now_ms().saturating_sub(started),
                ok,
            }
        })
        .collect()
}

/// The stats of the good samples, grouped by `key`. The groups come in key order.
fn grouped(samples: &[Sample], key: impl Fn(&Sample) -> u64) -> Vec<(u64, Stats)> {
    let mut groups: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for sample in samples.iter().filter(|sample| sample.ok) {
        groups.entry(key(sample)).or_default().push(sample.ms);
    }
    groups
        .into_iter()
        .map(|(key, timings)| (key, Stats::from_timings(&timings)))
        .collect()
}

/// Make the report from the timed samples.
fn make_report(
    preset: PresetArg,
    plan: &BenchPlan,
    image_count: usize,
    passes: u32,
    samples: &[Sample],
) -> BenchReport {
    let good: Vec<u64> = samples.iter().filter(|s| s.ok).map(|s| s.ms).collect();
    let per_image = grouped(samples, |s| s.image as u64 + 1)
        .into_iter()
        .map(|(image, stats)| ImageStats { image, stats });
    let timeline = grouped(samples, |s| s.offset_ms / 1000)
        .into_iter()
        .filter(|_| plan.duration_secs.is_some())
        .map(|(second, stats)| BucketPoint {
            second,
            median_ms: stats.median_ms,
        });
    BenchReport {
        preset: preset.name().to_owned(),
        image_count,
        passes,
        warmup: plan.warmup,
        errors: samples.len() - good.len(),
        overall: Stats::from_timings(&good),
        per_image: per_image.collect(),
        timeline: timeline.collect(),
    }
}

/// Time the model on `frames`. It runs the warmup passes, then the timed passes.
///
/// A pass runs the model once on each frame. A run that fails counts in `errors` and not in the
/// stats. A list of frames that is empty gives an empty report.
pub fn run_bench(
    inferer: &mut impl Inferer,
    frames: &[Frame],
    preset: PresetArg,
    plan: &BenchPlan,
    clock: &impl Clock,
) -> BenchReport {
    let request = TaskRequest {
        options: TaskOptions::preset(preset.preset()),
        form: None,
    };
    for _ in 0..plan.warmup {
        pass(inferer, frames, &request, clock, 0);
    }
    let origin = clock.now_ms();
    let (mut samples, mut passes) = (Vec::new(), 0);
    while !frames.is_empty() && keep_going(plan, passes, clock.now_ms().saturating_sub(origin)) {
        samples.extend(pass(inferer, frames, &request, clock, origin));
        passes += 1;
    }
    make_report(preset, plan, frames.len(), passes, &samples)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{HostInfo, render_json, render_table};
    use lens_pipeline::InferError;
    use lens_pipeline::fakes::{FakeClock, FakeInferer, generated_frame};
    use std::sync::Arc;

    fn frames(count: u64) -> Vec<Frame> {
        (1..=count).map(|id| generated_frame(id, 4, 4)).collect()
    }

    fn plan(runs: u32, warmup: u32, duration_secs: Option<u64>) -> BenchPlan {
        BenchPlan {
            runs,
            warmup,
            duration_secs,
        }
    }

    /// A model that takes a scripted time for each call. The script repeats. `None` makes the call
    /// fail after 1 ms.
    struct Scripted {
        clock: Arc<FakeClock>,
        script: Vec<Option<u64>>,
        calls: usize,
    }

    impl Scripted {
        fn new(clock: &Arc<FakeClock>, script: &[Option<u64>]) -> Self {
            Self {
                clock: Arc::clone(clock),
                script: script.to_vec(),
                calls: 0,
            }
        }
    }

    impl Inferer for Scripted {
        fn infer(&mut self, _: &Frame, _: &TaskRequest) -> Result<String, InferError> {
            let step = self.script[self.calls % self.script.len()];
            self.calls += 1;
            self.clock.advance(step.unwrap_or(1));
            step.map(|_| "{}".to_owned()).ok_or(InferError::NotReady)
        }
    }

    #[test]
    fn keep_going_follows_the_runs_and_then_the_duration() {
        let cases = [
            (plan(2, 0, None), 0, 0, true),
            (plan(2, 0, None), 1, 9_999, true),
            (plan(2, 0, None), 2, 0, false),
            (plan(2, 0, Some(3)), 2, 2_999, true),
            (plan(2, 0, Some(3)), 2, 3_000, false),
            (plan(2, 0, Some(3)), 1, 9_000, true),
        ];
        for (plan, passes, elapsed, expected) in cases {
            assert_eq!(
                keep_going(&plan, passes, elapsed),
                expected,
                "{plan:?} {passes} {elapsed}"
            );
        }
    }

    #[test]
    fn calls_the_model_for_warmup_and_timed_passes_but_counts_only_the_timed_ones() {
        let clock = Arc::new(FakeClock::new(1_000));
        let mut model = FakeInferer::repeating("{}", Arc::clone(&clock), 5);
        let log = model.log();
        let report = run_bench(
            &mut model,
            &frames(3),
            PresetArg::Objects,
            &plan(2, 1, None),
            &*clock,
        );
        assert_eq!(log.frame_ids(), vec![1, 2, 3, 1, 2, 3, 1, 2, 3]);
        assert_eq!(
            (report.image_count, report.passes, report.warmup),
            (3, 2, 1)
        );
        assert_eq!(report.overall.count, 6);
        assert_eq!(report.per_image.len(), 3);
        assert!(report.per_image.iter().all(|item| item.stats.count == 2));
        assert_eq!(report.timeline, Vec::<BucketPoint>::new());
    }

    #[test]
    fn a_failed_run_counts_as_an_error_and_not_in_the_stats() {
        let clock = Arc::new(FakeClock::new(0));
        let mut model = Scripted::new(&clock, &[Some(10), None, Some(30)]);
        let report = run_bench(
            &mut model,
            &frames(3),
            PresetArg::Fast,
            &plan(1, 0, None),
            &*clock,
        );
        assert_eq!(report.errors, 1);
        assert_eq!(report.overall.count, 2);
        assert_eq!(report.overall.median_ms, 20.0);
        assert_eq!(
            report.per_image.iter().map(|i| i.image).collect::<Vec<_>>(),
            vec![1, 3]
        );
    }

    #[test]
    fn a_duration_repeats_the_passes_and_fills_the_timeline() {
        let clock = Arc::new(FakeClock::new(50));
        let mut model = FakeInferer::repeating("{}", Arc::clone(&clock), 400);
        let report = run_bench(
            &mut model,
            &frames(2),
            PresetArg::Full,
            &plan(1, 0, Some(2)),
            &*clock,
        );
        // Each pass takes 800 ms. The time is over after 3 passes (2400 ms >= 2000 ms).
        assert_eq!(report.passes, 3);
        assert_eq!(report.overall.count, 6);
        let seconds: Vec<_> = report.timeline.iter().map(|p| p.second).collect();
        assert_eq!(seconds, vec![0, 1, 2]);
        let medians: Vec<f64> = report.timeline.iter().map(|p| p.median_ms).collect();
        assert_eq!(medians, vec![400.0; 3]);
    }

    #[test]
    fn no_frames_give_an_empty_report_even_with_a_duration() {
        let clock = Arc::new(FakeClock::new(0));
        let mut model = FakeInferer::repeating("{}", Arc::clone(&clock), 5);
        let report = run_bench(
            &mut model,
            &[],
            PresetArg::Fast,
            &plan(3, 2, Some(5)),
            &*clock,
        );
        assert_eq!(
            (report.passes, report.overall.count, report.errors),
            (0, 0, 0)
        );
        assert!(report.per_image.is_empty() && report.timeline.is_empty());
    }

    fn golden_report() -> BenchReport {
        let clock = Arc::new(FakeClock::new(0));
        let mut model = Scripted::new(
            &clock,
            &[Some(400), Some(700), Some(500), Some(800), Some(600), None],
        );
        run_bench(
            &mut model,
            &frames(2),
            PresetArg::Objects,
            &plan(2, 0, Some(3)),
            &*clock,
        )
    }

    fn host() -> HostInfo {
        HostInfo {
            os: "macos".into(),
            cpu: "Test CPU".into(),
        }
    }

    #[test]
    fn a_run_gives_the_golden_json() {
        let golden = include_str!("../tests/golden/bench.json");
        assert_eq!(render_json(&golden_report(), &host()), golden.trim_end());
    }

    #[test]
    fn a_run_gives_the_golden_table() {
        let golden = include_str!("../tests/golden/bench.txt");
        assert_eq!(render_table(&golden_report(), &host()), golden);
    }
}
