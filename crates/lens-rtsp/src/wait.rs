//! Injectable wait. The retry wait goes through it, so a test never sleeps.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

/// The longest sleep of a `StopWaiter` between two looks at the stop flag, in milliseconds.
pub const SLICE_MS: u64 = 100;

/// Something that can wait for a number of milliseconds.
pub trait Waiter: Send {
    /// Block for `ms` milliseconds.
    fn wait_ms(&self, ms: u64);
}

/// Real wait: it sleeps the current thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadWaiter;

impl Waiter for ThreadWaiter {
    fn wait_ms(&self, ms: u64) {
        thread::sleep(Duration::from_millis(ms));
    }
}

/// Cut `ms` into parts of `step` at most. The parts add up to `ms`. `step` must not be zero.
pub fn slices(ms: u64, step: u64) -> impl Iterator<Item = u64> {
    let rest = ms % step;
    (0..ms / step)
        .map(move |_| step)
        .chain((rest > 0).then_some(rest))
}

/// A wait that ends early when the stop flag is set. It waits in short slices through `inner`.
#[derive(Debug)]
pub struct StopWaiter<W> {
    inner: W,
    stop: Arc<AtomicBool>,
}

impl<W: Waiter> StopWaiter<W> {
    /// Wrap `inner`. The wait ends at the next slice after `stop` is set.
    pub fn new(inner: W, stop: Arc<AtomicBool>) -> Self {
        Self { inner, stop }
    }
}

impl<W: Waiter> Waiter for StopWaiter<W> {
    fn wait_ms(&self, ms: u64) {
        slices(ms, SLICE_MS)
            .take_while(|_| !self.stop.load(Ordering::Acquire))
            .for_each(|slice| self.inner.wait_ms(slice));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::RecordingWaiter;

    #[test]
    fn slices_add_up_to_the_wait() {
        let cases = [
            (0, vec![]),
            (30, vec![30]),
            (100, vec![100]),
            (250, vec![100, 100, 50]),
        ];
        for (ms, expected) in cases {
            assert_eq!(slices(ms, SLICE_MS).collect::<Vec<_>>(), expected);
        }
    }

    #[test]
    fn the_stop_waiter_waits_in_slices() {
        let inner = RecordingWaiter::new();
        let waiter = StopWaiter::new(inner.clone(), Arc::new(AtomicBool::new(false)));
        waiter.wait_ms(250);
        assert_eq!(inner.waits(), vec![100, 100, 50]);
    }

    #[test]
    fn the_stop_waiter_ends_at_once_when_the_flag_is_set() {
        let inner = RecordingWaiter::new();
        let waiter = StopWaiter::new(inner.clone(), Arc::new(AtomicBool::new(true)));
        waiter.wait_ms(8_000);
        assert_eq!(inner.waits(), Vec::<u64>::new());
    }
}
