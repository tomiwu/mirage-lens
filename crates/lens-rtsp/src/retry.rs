//! Retry policy: a pure state machine with an injected clock value.
//!
//! A rejected login is tried at most twice per device. Other failures wait 1, 2, 4, 8 and then
//! 15 seconds. The wait resets after 30 seconds of stable streaming.

use std::fmt;

/// The most failed logins that one device may have.
pub const MAX_LOGIN_FAILURES: u8 = 2;
/// The streaming time in milliseconds after which the back-off resets.
pub const STABLE_STREAM_MS: u64 = 30_000;
/// The wait in milliseconds after each failure in a row. The last value is the cap.
pub const BACKOFF_MS: [u64; 5] = [1_000, 2_000, 4_000, 8_000, 15_000];

/// What went wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The camera rejected the login.
    AuthRejected,
    /// Any other failure: no route, timeout, lost stream.
    Failed,
}

/// Why the policy stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GiveUpReason {
    /// The camera rejected the login too many times.
    LoginRejected,
}

impl fmt::Display for GiveUpReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LoginRejected => write!(
                f,
                "the camera rejected the login {MAX_LOGIN_FAILURES} times; check the credentials"
            ),
        }
    }
}

/// What the caller must do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Try again after the wait.
    Retry {
        /// The wait in milliseconds.
        wait_ms: u64,
    },
    /// Stop for good.
    GiveUp {
        /// Why the policy stops.
        reason: GiveUpReason,
    },
}

/// The retry state of one device.
#[derive(Debug, Clone, Default)]
pub struct RetryPolicy {
    login_failures: u8,
    step: usize,
    streaming_since: Option<u64>,
}

impl RetryPolicy {
    /// Make a policy with no failure on record.
    pub fn new() -> Self {
        Self::default()
    }

    /// Record that frames now flow. `now_ms` is the injected clock value.
    /// A second call before the next failure keeps the first time.
    pub fn mark_streaming(&mut self, now_ms: u64) {
        self.streaming_since.get_or_insert(now_ms);
    }

    /// Record a failure and decide what to do.
    pub fn next(&mut self, event: Event, now_ms: u64) -> Decision {
        self.reset_if_stable(now_ms);
        if event == Event::AuthRejected {
            self.login_failures = self.login_failures.saturating_add(1);
        }
        if self.login_failures >= MAX_LOGIN_FAILURES {
            Decision::GiveUp {
                reason: GiveUpReason::LoginRejected,
            }
        } else {
            Decision::Retry {
                wait_ms: self.advance(),
            }
        }
    }

    fn reset_if_stable(&mut self, now_ms: u64) {
        let stable = self
            .streaming_since
            .take()
            .is_some_and(|since| now_ms.saturating_sub(since) >= STABLE_STREAM_MS);
        if stable {
            self.step = 0;
        }
    }

    fn advance(&mut self) -> u64 {
        let wait = BACKOFF_MS[self.step.min(BACKOFF_MS.len() - 1)];
        self.step = self.step.saturating_add(1);
        wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GIVE_UP: Decision = Decision::GiveUp {
        reason: GiveUpReason::LoginRejected,
    };

    fn retry(wait_ms: u64) -> Decision {
        Decision::Retry { wait_ms }
    }

    #[test]
    fn first_auth_failure_retries() {
        let mut policy = RetryPolicy::new();
        assert_eq!(policy.next(Event::AuthRejected, 0), retry(1_000));
    }

    #[test]
    fn second_auth_failure_gives_up() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::AuthRejected, 0);
        assert_eq!(policy.next(Event::AuthRejected, 10), GIVE_UP);
    }

    #[test]
    fn later_auth_failure_still_gives_up() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::AuthRejected, 0);
        policy.next(Event::AuthRejected, 10);
        assert_eq!(policy.next(Event::AuthRejected, 20), GIVE_UP);
        assert_eq!(policy.next(Event::AuthRejected, 30), GIVE_UP);
    }

    #[test]
    fn other_failure_after_give_up_still_gives_up() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::AuthRejected, 0);
        policy.next(Event::AuthRejected, 10);
        assert_eq!(policy.next(Event::Failed, 20), GIVE_UP);
    }

    #[test]
    fn backoff_grows_and_stops_at_the_cap() {
        let mut policy = RetryPolicy::new();
        let waits: Vec<Decision> = (0..8).map(|i| policy.next(Event::Failed, i)).collect();
        let expected = [1_000, 2_000, 4_000, 8_000, 15_000, 15_000, 15_000, 15_000];
        assert_eq!(waits, expected.map(retry));
    }

    #[test]
    fn backoff_resets_after_stable_streaming() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::Failed, 0);
        policy.next(Event::Failed, 1);
        policy.mark_streaming(100);
        assert_eq!(
            policy.next(Event::Failed, 100 + STABLE_STREAM_MS),
            retry(1_000)
        );
        assert_eq!(
            policy.next(Event::Failed, 100 + STABLE_STREAM_MS),
            retry(2_000)
        );
    }

    #[test]
    fn backoff_stays_after_short_streaming() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::Failed, 0);
        policy.mark_streaming(100);
        assert_eq!(
            policy.next(Event::Failed, 100 + STABLE_STREAM_MS - 1),
            retry(2_000)
        );
    }

    #[test]
    fn streaming_mark_counts_once() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::Failed, 0);
        policy.mark_streaming(0);
        policy.next(Event::Failed, STABLE_STREAM_MS);
        assert_eq!(
            policy.next(Event::Failed, 10 * STABLE_STREAM_MS),
            retry(2_000)
        );
    }

    #[test]
    fn a_mark_on_each_frame_keeps_the_first_time() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::Failed, 0);
        for frame_ms in (0..=STABLE_STREAM_MS).step_by(1_000) {
            policy.mark_streaming(frame_ms);
        }
        assert_eq!(policy.next(Event::Failed, STABLE_STREAM_MS), retry(1_000));
    }

    #[test]
    fn stable_streaming_does_not_reset_login_failures() {
        let mut policy = RetryPolicy::new();
        policy.next(Event::AuthRejected, 0);
        policy.mark_streaming(10);
        assert_eq!(
            policy.next(Event::AuthRejected, 10 + STABLE_STREAM_MS),
            GIVE_UP
        );
    }

    #[test]
    fn mixed_events_share_the_backoff_and_count_logins() {
        let mut policy = RetryPolicy::new();
        assert_eq!(policy.next(Event::Failed, 0), retry(1_000));
        assert_eq!(policy.next(Event::AuthRejected, 1), retry(2_000));
        assert_eq!(policy.next(Event::Failed, 2), retry(4_000));
        assert_eq!(policy.next(Event::AuthRejected, 3), GIVE_UP);
    }

    #[test]
    fn give_up_reason_text_has_no_secret() {
        let text = GiveUpReason::LoginRejected.to_string();
        assert_eq!(
            text,
            "the camera rejected the login 2 times; check the credentials"
        );
    }
}
