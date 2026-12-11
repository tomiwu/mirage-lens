//! Fakes for tests: a waiter that records the waits and never sleeps.

use std::sync::{Arc, Mutex};

use crate::wait::Waiter;

/// A waiter that records each wait and returns at once.
#[derive(Debug, Clone, Default)]
pub struct RecordingWaiter {
    waits: Arc<Mutex<Vec<u64>>>,
}

impl RecordingWaiter {
    /// Make a waiter with no wait on record.
    pub fn new() -> Self {
        Self::default()
    }

    /// The waits so far, in milliseconds.
    pub fn waits(&self) -> Vec<u64> {
        self.waits
            .lock()
            .map(|waits| waits.clone())
            .unwrap_or_default()
    }
}

impl Waiter for RecordingWaiter {
    fn wait_ms(&self, ms: u64) {
        if let Ok(mut waits) = self.waits.lock() {
            waits.push(ms);
        }
    }
}
