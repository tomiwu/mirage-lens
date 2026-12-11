//! The `FrameSource` trait and the loop that feeds the slot.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::frame::Frame;
use crate::latest::Latest;

/// Error from a frame source.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    /// The connection to the device is lost.
    #[error("source disconnected")]
    Disconnected,
    /// The device rejected the login.
    #[error("source rejected the login")]
    AuthRejected,
    /// A frame could not be decoded.
    #[error("decode error: {0}")]
    Decode(String),
    /// Any other error.
    #[error("source error: {0}")]
    Other(String),
}

/// A producer of frames.
pub trait FrameSource {
    /// Read the next frame. `Ok(None)` is the end of the stream.
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError>;
}

/// Why `run_source` returned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceExit {
    /// The source reached the end of the stream.
    Ended,
    /// The stop flag was set.
    Stopped,
    /// The source returned an error.
    Failed(SourceError),
}

impl SourceExit {
    /// The text for the status line when the source stopped with an error. Else `None`.
    ///
    /// The text is the text of the `SourceError`. The source keeps credentials and URLs out of it.
    pub fn failure_text(&self) -> Option<String> {
        match self {
            Self::Failed(error) => Some(error.to_string()),
            Self::Ended | Self::Stopped => None,
        }
    }
}

fn step<S: FrameSource + ?Sized>(source: &mut S, slot: &Latest<Frame>) -> ControlFlow<SourceExit> {
    match source.next_frame() {
        Ok(Some(frame)) => {
            slot.put(frame);
            ControlFlow::Continue(())
        }
        Ok(None) => ControlFlow::Break(SourceExit::Ended),
        Err(error) => ControlFlow::Break(SourceExit::Failed(error)),
    }
}

/// Move frames from `source` to `slot` until the stream ends, an error comes or `stop` is set.
///
/// It checks `stop` before each read. It does not close the slot.
pub fn run_source<S: FrameSource + ?Sized>(
    source: &mut S,
    slot: &Latest<Frame>,
    stop: &AtomicBool,
) -> SourceExit {
    loop {
        if stop.load(Ordering::Acquire) {
            return SourceExit::Stopped;
        }
        if let ControlFlow::Break(exit) = step(source, slot) {
            return exit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::{FakeSource, generated_frame};
    use crate::latest::Take;
    use std::time::Duration;

    const LIMIT: Duration = Duration::from_secs(5);

    /// Source that sets the stop flag when it gives its second frame.
    struct StopOnSecond<'a> {
        stop: &'a AtomicBool,
        next_id: u64,
    }

    impl FrameSource for StopOnSecond<'_> {
        fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
            self.next_id += 1;
            self.stop.store(self.next_id >= 2, Ordering::Release);
            Ok(Some(generated_frame(self.next_id, 4, 4)))
        }
    }

    #[test]
    fn ends_when_the_source_ends() {
        let slot = Latest::new();
        let mut source = FakeSource::new(vec![
            Ok(Some(generated_frame(1, 4, 4))),
            Ok(Some(generated_frame(2, 4, 4))),
        ]);
        let exit = run_source(&mut source, &slot, &AtomicBool::new(false));
        assert_eq!(exit, SourceExit::Ended);
        assert_eq!(slot.dropped(), 1);
        assert_eq!(
            slot.take_timeout(LIMIT),
            Take::Value(generated_frame(2, 4, 4))
        );
    }

    #[test]
    fn stops_on_the_flag_before_any_read() {
        let slot = Latest::new();
        let mut source = FakeSource::new(vec![Ok(Some(generated_frame(1, 4, 4)))]);
        let exit = run_source(&mut source, &slot, &AtomicBool::new(true));
        assert_eq!(exit, SourceExit::Stopped);
        assert_eq!(slot.take_timeout(Duration::ZERO), Take::Timeout);
    }

    #[test]
    fn stops_on_the_flag_in_the_middle_of_a_stream() {
        let slot = Latest::new();
        let stop = AtomicBool::new(false);
        let mut source = StopOnSecond {
            stop: &stop,
            next_id: 0,
        };
        assert_eq!(run_source(&mut source, &slot, &stop), SourceExit::Stopped);
        assert_eq!(
            slot.take_timeout(LIMIT),
            Take::Value(generated_frame(2, 4, 4))
        );
    }

    #[test]
    fn fails_on_a_source_error() {
        let slot = Latest::new();
        let mut source = FakeSource::new(vec![
            Ok(Some(generated_frame(1, 4, 4))),
            Err(SourceError::Disconnected),
            Ok(Some(generated_frame(3, 4, 4))),
        ]);
        let exit = run_source(&mut source, &slot, &AtomicBool::new(false));
        assert_eq!(exit, SourceExit::Failed(SourceError::Disconnected));
        assert_eq!(
            slot.take_timeout(LIMIT),
            Take::Value(generated_frame(1, 4, 4))
        );
    }

    #[test]
    fn error_messages_are_clear() {
        let cases = [
            (SourceError::Disconnected, "source disconnected"),
            (SourceError::AuthRejected, "source rejected the login"),
            (
                SourceError::Decode("bad nal".into()),
                "decode error: bad nal",
            ),
            (SourceError::Other("boom".into()), "source error: boom"),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn failure_text_shows_only_a_failure() {
        let cases = [
            (SourceExit::Ended, None),
            (SourceExit::Stopped, None),
            (
                SourceExit::Failed(SourceError::AuthRejected),
                Some("source rejected the login"),
            ),
            (
                SourceExit::Failed(SourceError::Decode("H.265".into())),
                Some("decode error: H.265"),
            ),
        ];
        for (exit, text) in cases {
            assert_eq!(exit.failure_text().as_deref(), text);
        }
    }
}
