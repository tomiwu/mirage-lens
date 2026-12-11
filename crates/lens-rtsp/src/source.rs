//! `RtspSource`: a `FrameSource` for a real RTSP camera. A thin edge: the reconnect logic is
//! in `Driver`.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lens_core::config::Camera;
use lens_pipeline::{Clock, Frame, FrameSource, SourceError, SystemClock};
use tokio::runtime::Runtime;

use crate::annexb::avcc_to_annexb;
use crate::classify::Failure;
use crate::driver::{Driver, Link, Picture};
use crate::h264::H264Decoder;
use crate::net::{self, Connection, Sample};
use crate::retry::RetryPolicy;
use crate::stop::or_stopped;
use crate::wait::{StopWaiter, ThreadWaiter, Waiter};

/// The size of the length field of each NAL unit that `retina` gives.
const LENGTH_SIZE: u8 = 4;

/// A camera that gives decoded frames. The camera is read-only. The `net` module lists the RTSP
/// methods that the client sends.
#[derive(Debug)]
pub struct RtspSource(Driver<RtspLink>);

impl RtspSource {
    /// Connect with the real clock and the real wait.
    ///
    /// A rejected login is tried at most twice. Then it returns `AuthRejected`.
    pub fn connect(camera: &Camera, policy: RetryPolicy) -> Result<Self, SourceError> {
        Self::connect_with(
            camera,
            policy,
            Arc::new(SystemClock::new()),
            Box::new(ThreadWaiter),
        )
    }

    /// Connect as `connect` does, and let `stop` end the connect and the reads.
    ///
    /// When `stop` is set, a wait in the back-off or in a read ends, and `next_frame` returns
    /// `Ok(None)`.
    pub fn connect_until(
        camera: &Camera,
        policy: RetryPolicy,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, SourceError> {
        let waiter = StopWaiter::new(ThreadWaiter, Arc::clone(&stop));
        Self::open(
            camera,
            policy,
            Arc::new(SystemClock::new()),
            Box::new(waiter),
            stop,
        )
    }

    /// Connect with an injected clock and wait.
    pub fn connect_with(
        camera: &Camera,
        policy: RetryPolicy,
        clock: Arc<dyn Clock>,
        waiter: Box<dyn Waiter>,
    ) -> Result<Self, SourceError> {
        Self::open(camera, policy, clock, waiter, Arc::default())
    }

    fn open(
        camera: &Camera,
        policy: RetryPolicy,
        clock: Arc<dyn Clock>,
        waiter: Box<dyn Waiter>,
        stop: Arc<AtomicBool>,
    ) -> Result<Self, SourceError> {
        RtspLink::new(camera, Arc::clone(&stop))
            .and_then(|link| Driver::connect(link, policy, clock, waiter, stop))
            .map(Self)
    }
}

impl FrameSource for RtspSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        self.0.next_frame()
    }
}

/// The `retina` and `openh264` calls of the source.
struct RtspLink {
    camera: Camera,
    runtime: Runtime,
    decoder: H264Decoder,
    stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for RtspLink {
    /// It shows the camera without credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RtspLink")
            .field("camera", &self.camera)
            .finish_non_exhaustive()
    }
}

impl RtspLink {
    fn new(camera: &Camera, stop: Arc<AtomicBool>) -> Result<Self, SourceError> {
        let decoder = H264Decoder::new().map_err(Failure::into_error);
        net::runtime().and_then(|runtime| {
            decoder.map(|decoder| Self {
                camera: camera.clone(),
                runtime,
                decoder,
                stop,
            })
        })
    }
}

fn decode(decoder: &mut H264Decoder, sample: &Sample) -> Result<Option<Picture>, Failure> {
    avcc_to_annexb(
        &sample.data,
        LENGTH_SIZE,
        &sample.sps,
        &sample.pps,
        sample.keyframe,
    )
    .map_err(Failure::from_display)
    .and_then(|annexb| decoder.decode(&annexb))
}

impl Link for RtspLink {
    type Stream = Connection;

    fn open(&mut self) -> Result<Connection, Failure> {
        self.runtime
            .block_on(or_stopped(&self.stop, net::open(&self.camera)))
    }

    fn read(&mut self, connection: &mut Connection) -> Result<Option<Picture>, Failure> {
        let item = self
            .runtime
            .block_on(or_stopped(&self.stop, net::next_item(connection)));
        item.map(|item| net::sample_of(connection, item))
            .and_then(|sample| sample.map_or(Ok(None), |sample| decode(&mut self.decoder, &sample)))
    }

    /// `retina` needs the runtime when it drops a session.
    fn close(&mut self, connection: Connection) {
        let _guard = self.runtime.enter();
        drop(connection);
    }
}
