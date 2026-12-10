//! A one-slot channel where the newest value wins.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Result of `Latest::take_timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Take<T> {
    /// The slot held a value. The slot is now empty.
    Value(T),
    /// The time ran out and the slot is still empty.
    Timeout,
    /// The slot is empty and closed. No value will come.
    Closed,
}

#[derive(Debug)]
struct State<T> {
    value: Option<T>,
    closed: bool,
}

/// A slot that holds at most one value. A new value replaces an unread one.
///
/// Share it with `Arc`.
#[derive(Debug)]
pub struct Latest<T> {
    state: Mutex<State<T>>,
    ready: Condvar,
    dropped: AtomicU64,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn classify<T>(value: Option<T>, closed: bool) -> Take<T> {
    match (value, closed) {
        (Some(value), _) => Take::Value(value),
        (None, true) => Take::Closed,
        (None, false) => Take::Timeout,
    }
}

impl<T> Latest<T> {
    /// Make an empty, open slot.
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State {
                value: None,
                closed: false,
            }),
            ready: Condvar::new(),
            dropped: AtomicU64::new(0),
        }
    }

    /// Store a value. Return `true` when it replaced a value that nobody had read.
    pub fn put(&self, value: T) -> bool {
        let replaced = lock(&self.state).value.replace(value).is_some();
        self.dropped
            .fetch_add(u64::from(replaced), Ordering::Relaxed);
        self.ready.notify_one();
        replaced
    }

    /// Wait up to `timeout` for a value and take it.
    pub fn take_timeout(&self, timeout: Duration) -> Take<T> {
        let guard = lock(&self.state);
        let (mut guard, _) = self
            .ready
            .wait_timeout_while(guard, timeout, |s| s.value.is_none() && !s.closed)
            .unwrap_or_else(PoisonError::into_inner);
        let closed = guard.closed;
        classify(guard.value.take(), closed)
    }

    /// Close the slot. Wake every waiter. A stored value stays readable.
    pub fn close(&self) {
        lock(&self.state).closed = true;
        self.ready.notify_all();
    }

    /// Number of values that were replaced before anybody read them.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, mpsc};
    use std::thread;

    const LIMIT: Duration = Duration::from_secs(5);

    #[test]
    fn classify_covers_every_case() {
        assert_eq!(classify(Some(1), false), Take::Value(1));
        assert_eq!(classify(Some(1), true), Take::Value(1));
        assert_eq!(classify::<u8>(None, true), Take::Closed);
        assert_eq!(classify::<u8>(None, false), Take::Timeout);
    }

    #[test]
    fn put_reports_a_dropped_value() {
        let slot = Latest::default();
        assert!(!slot.put(1));
        assert!(slot.put(2));
        assert_eq!(slot.dropped(), 1);
        assert_eq!(slot.take_timeout(LIMIT), Take::Value(2));
        assert!(!slot.put(3));
        assert_eq!(slot.dropped(), 1);
    }

    #[test]
    fn take_times_out_on_empty_slot() {
        let slot: Latest<u8> = Latest::new();
        assert_eq!(slot.take_timeout(Duration::ZERO), Take::Timeout);
    }

    #[test]
    fn take_returns_closed_after_close() {
        let slot: Latest<u8> = Latest::new();
        slot.close();
        assert_eq!(slot.take_timeout(LIMIT), Take::Closed);
    }

    #[test]
    fn close_keeps_the_stored_value_readable() {
        let slot = Latest::new();
        slot.put(9);
        slot.close();
        assert_eq!(slot.take_timeout(LIMIT), Take::Value(9));
        assert_eq!(slot.take_timeout(LIMIT), Take::Closed);
    }

    #[test]
    fn close_wakes_a_waiting_thread() {
        let slot: Arc<Latest<u8>> = Arc::new(Latest::new());
        let (tx, rx) = mpsc::channel();
        let waiter = {
            let slot = Arc::clone(&slot);
            thread::spawn(move || tx.send(slot.take_timeout(LIMIT)).is_ok())
        };
        slot.close();
        assert_eq!(rx.recv_timeout(LIMIT), Ok(Take::Closed));
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn put_wakes_a_waiting_thread() {
        let slot: Arc<Latest<u8>> = Arc::new(Latest::new());
        let (tx, rx) = mpsc::channel();
        let waiter = {
            let slot = Arc::clone(&slot);
            thread::spawn(move || tx.send(slot.take_timeout(LIMIT)).is_ok())
        };
        slot.put(5);
        assert_eq!(rx.recv_timeout(LIMIT), Ok(Take::Value(5)));
        assert!(waiter.join().unwrap());
    }

    #[test]
    fn fast_producer_slow_consumer_keeps_the_newest() {
        const COUNT: u64 = 1000;
        let slot: Arc<Latest<u64>> = Arc::new(Latest::new());
        let producer = {
            let slot = Arc::clone(&slot);
            thread::spawn(move || {
                (0..COUNT).for_each(|id| {
                    slot.put(id);
                });
                slot.close();
            })
        };
        let mut taken = Vec::new();
        while let Take::Value(id) = slot.take_timeout(LIMIT) {
            taken.push(id);
        }
        producer.join().unwrap();
        assert!(taken.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(taken.last(), Some(&(COUNT - 1)));
        assert_eq!(slot.dropped(), COUNT - taken.len() as u64);
    }
}
