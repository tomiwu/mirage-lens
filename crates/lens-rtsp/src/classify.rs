//! Pure decisions on failures of the network edge.
//!
//! The edge code turns each `retina` error into a `Failure`. These functions then decide what to
//! do. They need no socket, so a table test covers them.

use lens_core::config::redact_url;
use lens_pipeline::SourceError;

use crate::retry::{Decision, Event, RetryPolicy};

/// The status codes that mean "the login is not accepted".
const AUTH_STATUS: [u16; 2] = [401, 403];

/// The class of a failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceErrorKind {
    /// The camera rejected the login.
    AuthRejected,
    /// The connection failed or was lost. The camera gave no answer.
    Disconnected,
    /// The camera answered with another error status.
    Other,
    /// The stream cannot be decoded. A retry does not help.
    Decode,
}

/// Class of a failure. `status` is the RTSP status code, when the camera answered.
pub fn classify_error(status: Option<u16>) -> SourceErrorKind {
    match status {
        Some(code) if AUTH_STATUS.contains(&code) => SourceErrorKind::AuthRejected,
        Some(_) => SourceErrorKind::Other,
        None => SourceErrorKind::Disconnected,
    }
}

/// A failure with its class and a text. The text holds no secret and no URL with credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The class of the failure.
    pub kind: SourceErrorKind,
    /// The first line of the message.
    pub text: String,
}

impl Failure {
    /// Make a failure from a class and a message. Only the first line is kept, with each URL in
    /// it redacted.
    pub fn new(kind: SourceErrorKind, message: &str) -> Self {
        Self {
            kind,
            text: redact_urls(message.lines().next().unwrap_or_default()),
        }
    }

    /// Make a failure from the status code and the message of a `retina` error.
    pub fn from_status(status: Option<u16>, message: &str) -> Self {
        Self::new(classify_error(status), message)
    }

    /// Make a decode failure from any error with a text.
    pub fn from_display(error: impl std::fmt::Display) -> Self {
        Self::decode(&error.to_string())
    }

    /// Make a decode failure.
    pub fn decode(message: &str) -> Self {
        Self::new(SourceErrorKind::Decode, message)
    }

    /// The error that the `FrameSource` returns for this failure.
    pub fn into_error(self) -> SourceError {
        match self.kind {
            SourceErrorKind::AuthRejected => SourceError::AuthRejected,
            SourceErrorKind::Disconnected => SourceError::Disconnected,
            _ => self.into_text_error(),
        }
    }

    /// The error for a failure that keeps its text.
    fn into_text_error(self) -> SourceError {
        if self.kind == SourceErrorKind::Decode {
            SourceError::Decode(self.text)
        } else {
            SourceError::Other(self.text)
        }
    }
}

/// Replace each word that holds `://` with the output of `redact_url`. A `retina` error text can
/// hold the request URL, and its query can hold a password.
fn redact_urls(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            if word.contains("://") {
                redact_url(word)
            } else {
                word.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The retry event for a class of failure.
pub fn event_for(kind: SourceErrorKind) -> Event {
    match kind {
        SourceErrorKind::AuthRejected => Event::AuthRejected,
        _ => Event::Failed,
    }
}

/// Record a failure in the policy. Return the wait in milliseconds, or the final error.
pub fn next_wait(
    policy: &mut RetryPolicy,
    failure: Failure,
    now_ms: u64,
) -> Result<u64, SourceError> {
    if failure.kind == SourceErrorKind::Decode {
        return Err(failure.into_error());
    }
    match policy.next(event_for(failure.kind), now_ms) {
        Decision::Retry { wait_ms } => Ok(wait_ms),
        Decision::GiveUp { .. } => Err(SourceError::AuthRejected),
    }
}

/// Index of the first video stream, from the media names of the streams.
pub fn pick_video(media: &[&str]) -> Option<usize> {
    media
        .iter()
        .position(|name| name.eq_ignore_ascii_case("video"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_status_codes() {
        let cases = [
            (Some(401), SourceErrorKind::AuthRejected),
            (Some(403), SourceErrorKind::AuthRejected),
            (Some(404), SourceErrorKind::Other),
            (Some(500), SourceErrorKind::Other),
            (None, SourceErrorKind::Disconnected),
        ];
        for (status, expected) in cases {
            assert_eq!(classify_error(status), expected, "status {status:?}");
        }
    }

    #[test]
    fn failure_keeps_only_the_first_line() {
        let failure = Failure::from_status(Some(404), "not found\nconn: 192.0.2.7\nmsg: x");
        assert_eq!(failure.text, "not found");
        assert_eq!(Failure::new(SourceErrorKind::Other, "").text, "");
    }

    #[test]
    fn failure_redacts_each_url() {
        let failure = Failure::from_status(
            Some(200),
            "DESCRIBE response at rtsp://viewer:s3cret@192.0.2.7/cam?password=s3cret has \
             unexpected content type text/html",
        );
        assert_eq!(
            failure.text,
            "DESCRIBE response at rtsp://192.0.2.7/cam?password=*** has unexpected content type \
             text/html"
        );
        assert_eq!(Failure::decode("bad \"x://\"").text, "bad <invalid url>");
    }

    #[test]
    fn maps_failures_to_source_errors() {
        let cases = [
            (
                Failure::from_status(Some(401), "x"),
                SourceError::AuthRejected,
            ),
            (Failure::from_status(None, "x"), SourceError::Disconnected),
            (
                Failure::from_status(Some(404), "gone"),
                SourceError::Other("gone".into()),
            ),
            (Failure::decode("bad"), SourceError::Decode("bad".into())),
        ];
        for (failure, expected) in cases {
            assert_eq!(failure.into_error(), expected);
        }
    }

    #[test]
    fn maps_kinds_to_retry_events() {
        assert_eq!(
            event_for(SourceErrorKind::AuthRejected),
            Event::AuthRejected
        );
        for kind in [SourceErrorKind::Disconnected, SourceErrorKind::Other] {
            assert_eq!(event_for(kind), Event::Failed);
        }
    }

    #[test]
    fn waits_then_gives_up_after_two_rejected_logins() {
        let mut policy = RetryPolicy::new();
        let rejected = || Failure::from_status(Some(401), "x");
        assert_eq!(next_wait(&mut policy, rejected(), 0), Ok(1_000));
        assert_eq!(
            next_wait(&mut policy, rejected(), 0),
            Err(SourceError::AuthRejected)
        );
    }

    #[test]
    fn backs_off_after_a_lost_connection() {
        let mut policy = RetryPolicy::new();
        let lost = || Failure::from_status(None, "x");
        assert_eq!(next_wait(&mut policy, lost(), 0), Ok(1_000));
        assert_eq!(next_wait(&mut policy, lost(), 0), Ok(2_000));
    }

    #[test]
    fn never_retries_a_decode_failure() {
        let mut policy = RetryPolicy::new();
        assert_eq!(
            next_wait(&mut policy, Failure::decode("H.265 is not supported"), 0),
            Err(SourceError::Decode("H.265 is not supported".into()))
        );
    }

    #[test]
    fn picks_the_first_video_stream() {
        assert_eq!(pick_video(&["audio", "video", "video"]), Some(1));
        assert_eq!(pick_video(&["Video"]), Some(0));
        assert_eq!(pick_video(&["audio", "application"]), None);
        assert_eq!(pick_video(&[]), None);
    }
}
