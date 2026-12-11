//! Summary numbers of a list of timings.

use serde::Serialize;

/// Summary of a list of timings in milliseconds. An empty list gives all zero.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Stats {
    /// Number of timings.
    pub count: usize,
    /// The smallest timing.
    pub min_ms: f64,
    /// The median. For an even count it is the mean of the two middle timings.
    pub median_ms: f64,
    /// The 95th percentile by the nearest-rank method.
    pub p95_ms: f64,
    /// The mean, rounded to two decimals.
    pub mean_ms: f64,
    /// The largest timing.
    pub max_ms: f64,
}

/// Convert a timing to `f64`. Timings in milliseconds are far below 2^53.
#[allow(clippy::cast_precision_loss)]
fn float(value: u64) -> f64 {
    value as f64
}

/// Round to two decimals.
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// The median of a sorted, non-empty list.
fn median(sorted: &[u64]) -> f64 {
    let mid = sorted.len() / 2;
    match sorted.len() % 2 {
        1 => float(sorted[mid]),
        _ => float(sorted[mid - 1] + sorted[mid]) / 2.0,
    }
}

/// The nearest-rank percentile of a sorted, non-empty list: the value at rank
/// `ceil(percent / 100 * count)`, counted from 1.
fn nearest_rank(sorted: &[u64], percent: usize) -> f64 {
    let rank = (percent * sorted.len()).div_ceil(100).max(1);
    float(sorted[rank - 1])
}

impl Stats {
    /// Summarise `timings`. The list may have any order.
    pub fn from_timings(timings: &[u64]) -> Self {
        let mut sorted = timings.to_vec();
        sorted.sort_unstable();
        let (Some(&min), Some(&max)) = (sorted.first(), sorted.last()) else {
            return Self::default();
        };
        Self {
            count: sorted.len(),
            min_ms: float(min),
            median_ms: median(&sorted),
            p95_ms: nearest_rank(&sorted, 95),
            mean_ms: round2(float(sorted.iter().sum()) / float(sorted.len() as u64)),
            max_ms: float(max),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(timings: &[u64]) -> (usize, f64, f64, f64, f64, f64) {
        let s = Stats::from_timings(timings);
        (
            s.count,
            s.min_ms,
            s.median_ms,
            s.p95_ms,
            s.mean_ms,
            s.max_ms,
        )
    }

    #[test]
    fn an_empty_list_gives_zero() {
        assert_eq!(Stats::from_timings(&[]), Stats::default());
    }

    #[test]
    fn one_timing_gives_the_same_value_everywhere() {
        assert_eq!(stats(&[7]), (1, 7.0, 7.0, 7.0, 7.0, 7.0));
    }

    #[test]
    fn two_timings_use_the_mean_as_median() {
        assert_eq!(stats(&[10, 4]), (2, 4.0, 7.0, 10.0, 7.0, 10.0));
    }

    #[test]
    fn an_odd_count_uses_the_middle_timing() {
        assert_eq!(stats(&[9, 1, 5]), (3, 1.0, 5.0, 9.0, 5.0, 9.0));
    }

    #[test]
    fn an_even_count_uses_the_mean_of_the_two_middle_timings() {
        assert_eq!(stats(&[1, 2, 3, 10]), (4, 1.0, 2.5, 10.0, 4.0, 10.0));
    }

    #[test]
    fn the_mean_is_rounded_to_two_decimals() {
        assert_eq!(Stats::from_timings(&[1, 1, 2]).mean_ms, 1.33);
    }

    #[test]
    fn p95_follows_the_nearest_rank_rule() {
        // (count, expected p95 of the timings 1..=count)
        let cases = [
            (1, 1.0),
            (19, 19.0),
            (20, 19.0),
            (21, 20.0),
            (100, 95.0),
            (101, 96.0),
        ];
        for (count, expected) in cases {
            let timings: Vec<u64> = (1..=count).collect();
            assert_eq!(
                Stats::from_timings(&timings).p95_ms,
                expected,
                "count {count}"
            );
        }
    }
}
