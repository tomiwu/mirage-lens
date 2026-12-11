//! Injectable wait. The retry wait goes through it, so a test never sleeps.

use std::thread;
use std::time::Duration;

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
