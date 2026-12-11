//! Injectable clock.

use std::time::{Duration, Instant};

/// A source of monotonic time in milliseconds.
pub trait Clock: Send + Sync {
    /// Milliseconds since an origin that never changes.
    fn now_ms(&self) -> u64;
}

/// Real clock. It counts milliseconds since its creation.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    start: Instant,
}

impl SystemClock {
    /// Start a clock at zero.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// A way to wait for a number of milliseconds. A fake model uses it to take time.
pub trait Pause: Send + Sync + std::fmt::Debug {
    /// Wait for `ms` milliseconds.
    fn pause_ms(&self, ms: u64);
}

/// Real pause. It sleeps the calling thread. Tests use `FakeClock` instead.
#[derive(Debug, Clone, Copy, Default)]
pub struct SleepPause;

impl Pause for SleepPause {
    fn pause_ms(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_never_goes_back() {
        let clock = SystemClock::default();
        let first = clock.now_ms();
        let second = clock.now_ms();
        assert!(second >= first);
    }
}
