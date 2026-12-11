//! `RtspSource`: a `FrameSource` for a real RTSP camera.

use std::sync::Arc;

use lens_core::config::Camera;
use lens_pipeline::{Clock, Frame, FrameSource, SourceError, SystemClock};
use tokio::runtime::{Builder, Runtime};

use crate::annexb::avcc_to_annexb;
use crate::classify::{Failure, SourceErrorKind, next_wait};
use crate::h264::{H264Decoder, Picture};
use crate::net::{self, Connection, Sample};
use crate::retry::RetryPolicy;
use crate::wait::{ThreadWaiter, Waiter};

/// The size of the length field of each NAL unit that `retina` gives.
const LENGTH_SIZE: u8 = 4;

/// A camera that gives decoded frames. The camera is read-only: DESCRIBE, SETUP, PLAY.
pub struct RtspSource {
    camera: Camera,
    policy: RetryPolicy,
    clock: Arc<dyn Clock>,
    waiter: Box<dyn Waiter>,
    runtime: Runtime,
    decoder: H264Decoder,
    connection: Option<Connection>,
    next_id: u64,
}

impl std::fmt::Debug for RtspSource {
    /// It shows the camera without credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RtspSource")
            .field("camera", &self.camera)
            .finish_non_exhaustive()
    }
}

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

    /// Connect with an injected clock and wait.
    pub fn connect_with(
        camera: &Camera,
        policy: RetryPolicy,
        clock: Arc<dyn Clock>,
        waiter: Box<dyn Waiter>,
    ) -> Result<Self, SourceError> {
        let runtime = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|error| SourceError::Other(error.to_string()))?;
        let decoder = H264Decoder::new().map_err(Failure::into_error)?;
        let mut source = Self {
            camera: camera.clone(),
            policy,
            clock,
            waiter,
            runtime,
            decoder,
            connection: None,
            next_id: 0,
        };
        source.establish()?;
        Ok(source)
    }

    /// Drop the connection. `retina` needs the runtime when it drops a session.
    fn close(&mut self) {
        let _guard = self.runtime.enter();
        self.connection = None;
    }

    /// Open the stream when it is closed. Retry as the policy says.
    fn establish(&mut self) -> Result<(), SourceError> {
        while self.connection.is_none() {
            self.try_open()?;
        }
        Ok(())
    }

    /// One try to open the stream. A failure goes to the retry policy.
    fn try_open(&mut self) -> Result<(), SourceError> {
        match self.runtime.block_on(net::open(&self.camera)) {
            Ok(connection) => {
                self.connection = Some(connection);
                Ok(())
            }
            Err(failure) => self.back_off(failure),
        }
    }

    /// Record a failure and wait. Return the final error when the policy gives up.
    fn back_off(&mut self, failure: Failure) -> Result<(), SourceError> {
        let wait_ms = next_wait(&mut self.policy, failure, self.clock.now_ms())?;
        self.waiter.wait_ms(wait_ms);
        Ok(())
    }

    /// Read one item. A video sample gives a frame. Any other item gives `None`.
    fn read_item(&mut self) -> Result<Option<Frame>, Failure> {
        let Some(connection) = self.connection.as_mut() else {
            return Err(Failure::from_status(None, "not connected"));
        };
        let item = self
            .runtime
            .block_on(net::next_item(connection))
            .unwrap_or_else(|| Err(Failure::from_status(None, "the stream ended")))?;
        let Some(sample) = net::sample_of(connection, item) else {
            return Ok(None);
        };
        self.decode(&sample)
    }

    fn decode(&mut self, sample: &Sample) -> Result<Option<Frame>, Failure> {
        let annexb = avcc_to_annexb(
            &sample.data,
            LENGTH_SIZE,
            &sample.sps,
            &sample.pps,
            sample.keyframe,
        )
        .map_err(Failure::from_display)?;
        let picture = self.decoder.decode(&annexb)?;
        picture.map(|picture| self.build(picture)).transpose()
    }

    fn build(&mut self, picture: Picture) -> Result<Frame, Failure> {
        let now_ms = self.clock.now_ms();
        self.policy.mark_streaming(now_ms);
        self.next_id += 1;
        Frame::new(
            self.next_id,
            picture.width,
            picture.height,
            picture.rgb.into(),
            now_ms,
        )
        .map_err(Failure::from_display)
    }

    /// One step: read an item, or recover from a failure.
    fn step(&mut self) -> Result<Option<Frame>, SourceError> {
        self.establish()?;
        match self.read_item() {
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

impl Drop for RtspSource {
    fn drop(&mut self) {
        self.close();
    }
}

impl FrameSource for RtspSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, SourceError> {
        loop {
            if let Some(frame) = self.step()? {
                return Ok(Some(frame));
            }
        }
    }
}
