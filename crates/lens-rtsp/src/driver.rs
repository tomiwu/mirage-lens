//! The reconnect loop of a camera source. It is pure: the network calls come through `Link`.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lens_pipeline::{Clock, Frame, FrameSource, SourceError};

use crate::classify::{Failure, SourceErrorKind, next_wait};
use crate::retry::RetryPolicy;
use crate::wait::Waiter;

/// One decoded picture in packed RGB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel bytes, three per pixel.
    pub rgb: Vec<u8>,
}

impl Picture {
    /// Make a picture. A side that does not fit in `u32` is a decode failure.
    pub fn new(width: usize, height: usize, rgb: Vec<u8>) -> Result<Self, Failure> {
        Ok(Self {
            width: u32::try_from(width).map_err(Failure::from_display)?,
            height: u32::try_from(height).map_err(Failure::from_display)?,
            rgb,
        })
    }
}

/// The network calls of a camera source.
pub trait Link {
    /// An open stream.
    type Stream;
    /// Open a stream.
    fn open(&mut self) -> Result<Self::Stream, Failure>;
    /// Read one item. `Ok(None)` means an item with no picture.
    fn read(&mut self, stream: &mut Self::Stream) -> Result<Option<Picture>, Failure>;
    /// Close a stream.
    fn close(&mut self, stream: Self::Stream);
}

/// A `FrameSource` that opens a stream, reads it and opens it again as the `RetryPolicy` says.
///
/// When the policy gives up, the driver keeps the error. It never opens a stream again.
pub struct Driver<L: Link> {
    link: L,
    policy: RetryPolicy,
    clock: Arc<dyn Clock>,
    waiter: Box<dyn Waiter>,
    stream: Option<L::Stream>,
    stopped: Option<SourceError>,
    stop: Arc<AtomicBool>,
    last_id: u64,
}

impl<L: Link + fmt::Debug> fmt::Debug for Driver<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Driver")
            .field("link", &self.link)
            .field("last_id", &self.last_id)
            .finish_non_exhaustive()
    }
}

impl<L: Link> Driver<L> {
    /// Open the first stream. Retry as the policy says.
    pub fn connect(
        link: L,
        policy: RetryPolicy,
        clock: Arc<dyn Clock>,
        waiter: Box<dyn Waiter>,
    ) -> Result<Self, SourceError> {
        Self::connect_until(
            link,
            policy,
            clock,
            waiter,
            Arc::new(AtomicBool::new(false)),
        )
    }

    /// Like `connect`, but `stop` ends it. When `stop` is set, the driver opens no stream and
    /// `next_frame` returns `Ok(None)`. The `waiter` and the `link` must end their own waits.
    pub fn connect_until(
        link: L,
        policy: RetryPolicy,
        clock: Arc<dyn Clock>,
        waiter: Box<dyn Waiter>,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, SourceError> {
        let mut driver = Self {
            link,
            policy,
            clock,
            waiter,
            stream: None,
            stopped: None,
            stop,
            last_id: 0,
        };
        driver.establish().map(|()| driver)
    }

    fn establish(&mut self) -> Result<(), SourceError> {
        while self.stream.is_none() && !self.is_stopped() {
            self.try_open()?;
        }
        Ok(())
    }

    fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn try_open(&mut self) -> Result<(), SourceError> {
        if let Some(error) = &self.stopped {
            return Err(error.clone());
        }
        match self.link.open() {
            Ok(stream) => {
                self.stream = Some(stream);
                Ok(())
            }
            Err(failure) => self.back_off(failure),
        }
    }

    /// Record a failure and wait. The final error stops the driver.
    fn back_off(&mut self, failure: Failure) -> Result<(), SourceError> {
        let wait_ms = next_wait(&mut self.policy, failure, self.clock.now_ms())
            .inspect_err(|error| self.stopped = Some(error.clone()))?;
        self.waiter.wait_ms(wait_ms);
        Ok(())
    }

    fn close(&mut self) {
        if let Some(stream) = self.stream.take() {
            self.link.close(stream);
        }
    }

    fn read(&mut self) -> Result<Option<Frame>, Failure> {
        self.stream
            .as_mut()
            .map(|stream| self.link.read(stream))
            .transpose()
            .map(Option::flatten)
            .and_then(|picture| picture.map(|picture| self.build(picture)).transpose())
    }

    fn build(&mut self, picture: Picture) -> Result<Frame, Failure> {
        let now_ms = self.clock.now_ms();
        self.policy.mark_streaming(now_ms);
        self.last_id += 1;
        Frame::new(
            self.last_id,
            picture.width,
            picture.height,
            picture.rgb.into(),
            now_ms,
        )
        .map_err(Failure::from_display)
    }

    fn step(&mut self) -> Result<Option<Frame>, SourceError> {
        self.establish()?;
        match self.read() {
            Ok(frame) => Ok(frame),
            Err(failure) => self.recover(failure),
        }
    }

    /// A bad picture is skipped. Any other failure closes the stream and backs off.
    fn recover(&mut self, failure: Failure) -> Result<Option<Frame>, SourceError> {
        if failure.kind != SourceErrorKind::Decode {
            self.close();
            self.back_off(failure)?;
        }
        Ok(None)
    }
}

impl<L: Link> Drop for Driver<L> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<L: Link> FrameSource for Driver<L> {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        while !self.is_stopped() {
            if let Some(frame) = self.step()? {
                return Ok(Some(frame));
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use lens_pipeline::fakes::FakeClock;

    use super::*;
    use crate::fakes::RecordingWaiter;

    /// What the fake link did, in order.
    type Log = Rc<RefCell<Vec<String>>>;

    /// A link that gives scripted results. Stream `n` is the `n`-th open stream.
    struct FakeLink {
        opens: VecDeque<Result<(), Failure>>,
        reads: VecDeque<Result<Option<Picture>, Failure>>,
        opened: u32,
        log: Log,
        stop_on_read: Option<Arc<AtomicBool>>,
    }

    impl Link for FakeLink {
        type Stream = u32;

        fn open(&mut self) -> Result<u32, Failure> {
            self.log.borrow_mut().push("open".into());
            let result = self.opens.pop_front().unwrap_or(Ok(()));
            result.map(|()| {
                self.opened += 1;
                self.opened
            })
        }

        fn read(&mut self, stream: &mut u32) -> Result<Option<Picture>, Failure> {
            self.log.borrow_mut().push(format!("read {stream}"));
            if let Some(stop) = &self.stop_on_read {
                stop.store(true, Ordering::Release);
            }
            self.reads
                .pop_front()
                .unwrap_or_else(|| Err(lost("no more reads")))
        }

        fn close(&mut self, stream: u32) {
            self.log.borrow_mut().push(format!("close {stream}"));
        }
    }

    fn rejected() -> Failure {
        Failure::from_status(Some(401), "unauthorized")
    }

    fn lost(text: &str) -> Failure {
        Failure::from_status(None, text)
    }

    fn picture() -> Picture {
        Picture::new(2, 1, vec![0; 6]).unwrap()
    }

    struct Setup {
        clock: Arc<FakeClock>,
        waiter: RecordingWaiter,
        log: Log,
    }

    fn connect(
        opens: Vec<Result<(), Failure>>,
        reads: Vec<Result<Option<Picture>, Failure>>,
    ) -> (Result<Driver<FakeLink>, SourceError>, Setup) {
        let setup = Setup {
            clock: Arc::new(FakeClock::new(7)),
            waiter: RecordingWaiter::new(),
            log: Log::default(),
        };
        let link = FakeLink {
            opens: opens.into(),
            reads: reads.into(),
            opened: 0,
            log: Rc::clone(&setup.log),
            stop_on_read: None,
        };
        let driver = Driver::connect(
            link,
            RetryPolicy::new(),
            setup.clock.clone(),
            Box::new(setup.waiter.clone()),
        );
        (driver, setup)
    }

    fn connect_stopped(stop: &Arc<AtomicBool>, link: FakeLink, setup: &Setup) -> Driver<FakeLink> {
        Driver::connect_until(
            link,
            RetryPolicy::new(),
            setup.clock.clone(),
            Box::new(setup.waiter.clone()),
            Arc::clone(stop),
        )
        .unwrap()
    }

    fn log(setup: &Setup) -> Vec<String> {
        setup.log.borrow().clone()
    }

    #[test]
    fn picture_rejects_a_side_that_does_not_fit_in_u32() {
        assert_eq!(picture().width, 2);
        assert!(Picture::new(usize::MAX, 1, Vec::new()).is_err());
        assert!(Picture::new(1, usize::MAX, Vec::new()).is_err());
    }

    #[test]
    fn connect_backs_off_until_the_stream_opens() {
        let (driver, setup) = connect(vec![Err(lost("a")), Err(lost("b")), Ok(())], vec![]);
        assert!(driver.is_ok());
        assert_eq!(setup.waiter.waits(), vec![1_000, 2_000]);
        assert_eq!(log(&setup), ["open", "open", "open"]);
    }

    #[test]
    fn connect_stops_after_two_rejected_logins() {
        let (driver, setup) = connect(vec![Err(rejected()), Err(rejected())], vec![]);
        assert_eq!(driver.err(), Some(SourceError::AuthRejected));
        assert_eq!(setup.waiter.waits(), vec![1_000]);
        assert_eq!(log(&setup), ["open", "open"]);
    }

    #[test]
    fn connect_never_retries_an_unsupported_codec() {
        let (driver, setup) = connect(vec![Err(Failure::decode("H.265"))], vec![]);
        assert_eq!(driver.err(), Some(SourceError::Decode("H.265".into())));
        assert_eq!(setup.waiter.waits(), Vec::<u64>::new());
    }

    #[test]
    fn gives_frames_with_rising_ids_and_the_clock_time() {
        let reads = vec![Ok(Some(picture())), Ok(None), Ok(Some(picture()))];
        let (driver, setup) = connect(vec![], reads);
        let mut driver = driver.unwrap();
        let first = driver.next_frame().unwrap().unwrap();
        setup.clock.set(9);
        let second = driver.next_frame().unwrap().unwrap();
        assert_eq!((first.id, first.captured_ms), (1, 7));
        assert_eq!((second.id, second.captured_ms), (2, 9));
        assert_eq!((second.width, second.height), (2, 1));
        assert_eq!(log(&setup), ["open", "read 1", "read 1", "read 1"]);
    }

    #[test]
    fn skips_a_bad_picture_and_keeps_the_stream() {
        let bad = Picture {
            width: 4,
            height: 4,
            rgb: Vec::new(),
        };
        let reads = vec![
            Err(Failure::decode("bad")),
            Ok(Some(bad)),
            Ok(Some(picture())),
        ];
        let (driver, setup) = connect(vec![], reads);
        let frame = driver.unwrap().next_frame().unwrap().unwrap();
        assert_eq!(frame.id, 2);
        assert_eq!(setup.waiter.waits(), Vec::<u64>::new());
        assert_eq!(log(&setup)[..4], ["open", "read 1", "read 1", "read 1"]);
    }

    #[test]
    fn reopens_after_a_lost_stream() {
        let reads = vec![Err(lost("gone")), Ok(Some(picture()))];
        let (driver, setup) = connect(vec![], reads);
        let frame = driver.unwrap().next_frame().unwrap().unwrap();
        assert_eq!(frame.id, 1);
        assert_eq!(setup.waiter.waits(), vec![1_000]);
        assert_eq!(
            log(&setup)[..5],
            ["open", "read 1", "close 1", "open", "read 2"]
        );
    }

    #[test]
    fn never_opens_again_after_it_gives_up() {
        let reads = vec![Err(rejected())];
        let (driver, setup) = connect(vec![Ok(()), Err(rejected())], reads);
        let mut driver = driver.unwrap();
        assert_eq!(driver.next_frame(), Err(SourceError::AuthRejected));
        assert_eq!(driver.next_frame(), Err(SourceError::AuthRejected));
        assert_eq!(log(&setup), ["open", "read 1", "close 1", "open"]);
    }

    fn fake_link(setup: &Setup, reads: Vec<Result<Option<Picture>, Failure>>) -> FakeLink {
        FakeLink {
            opens: VecDeque::new(),
            reads: reads.into(),
            opened: 0,
            log: Rc::clone(&setup.log),
            stop_on_read: None,
        }
    }

    fn setup() -> Setup {
        Setup {
            clock: Arc::new(FakeClock::new(7)),
            waiter: RecordingWaiter::new(),
            log: Log::default(),
        }
    }

    #[test]
    fn a_set_stop_flag_opens_no_stream_and_ends_the_source() {
        let setup = setup();
        let stop = Arc::new(AtomicBool::new(true));
        let mut driver = connect_stopped(&stop, fake_link(&setup, vec![]), &setup);
        assert_eq!(driver.next_frame(), Ok(None));
        assert_eq!(log(&setup), Vec::<String>::new());
    }

    #[test]
    fn a_stop_in_the_middle_of_a_read_ends_the_source_without_a_new_open() {
        let setup = setup();
        let stop = Arc::new(AtomicBool::new(false));
        let mut link = fake_link(&setup, vec![Err(lost("gone"))]);
        link.stop_on_read = Some(Arc::clone(&stop));
        let mut driver = connect_stopped(&stop, link, &setup);
        assert_eq!(driver.next_frame(), Ok(None));
        assert_eq!(log(&setup), ["open", "read 1", "close 1"]);
        assert_eq!(driver.next_frame(), Ok(None));
        assert_eq!(log(&setup), ["open", "read 1", "close 1"]);
    }

    #[test]
    fn closes_the_open_stream_on_drop() {
        let (driver, setup) = connect(vec![], vec![]);
        drop(driver);
        assert_eq!(log(&setup), ["open", "close 1"]);
    }
}
