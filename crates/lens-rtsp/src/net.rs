//! The network edge: `retina` calls. Each function here is thin. Decisions live in
//! `classify`, `describe` and `driver`.
//!
//! The camera is read-only. The client sends `OPTIONS`, `DESCRIBE`, `SETUP`, `PLAY` and
//! `TEARDOWN`. During PLAY, `retina` also sends a keepalive with no body: `OPTIONS` first, then
//! `GET_PARAMETER`, or `SET_PARAMETER` when the camera lists only `SET_PARAMETER`. `retina` 0.4.22
//! has no option to select the method.
//!
//! The rule: the client never sends `SET_PARAMETER` with a body, or any other write method. A
//! keepalive with no body (`OPTIONS`, `GET_PARAMETER` or `SET_PARAMETER`) is allowed.

use std::future::poll_fn;
use std::pin::Pin;

use futures_util::{FutureExt, Stream, TryFutureExt};
use lens_core::config::Camera;
use retina::client::{
    Credentials, Demuxed, Described, PlayOptions, Session, SessionOptions, SetupOptions, Transport,
};
use retina::codec::{CodecItem, FrameFormat, ParametersRef, VideoParameters, VideoParametersCodec};
use tokio::runtime::{Builder, Runtime};

use crate::classify::{Failure, pick_video};
use crate::describe::{pick_fps, stream_info};
use crate::stream::{StreamInfo, check_supported, codec_from_encoding_name};

/// The name that the client gives to the camera. It holds no secret.
const USER_AGENT: &str = "mirage-lens";

/// An open, playing stream.
pub struct Connection {
    demuxed: Demuxed,
    stream_id: usize,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("stream_id", &self.stream_id)
            .finish_non_exhaustive()
    }
}

/// A described session and the index of its video stream.
struct VideoSession {
    session: Session<Described>,
    index: usize,
}

/// A video sample with the parameter sets that go with it.
#[derive(Debug)]
pub struct Sample {
    /// NAL units, each with a four byte length.
    pub data: Vec<u8>,
    /// True when the sample is a random access point.
    pub keyframe: bool,
    /// Sequence parameter set.
    pub sps: Vec<u8>,
    /// Picture parameter set.
    pub pps: Vec<u8>,
}

impl From<retina::Error> for Failure {
    fn from(error: retina::Error) -> Self {
        Self::from_status(error.status_code(), &error.to_string())
    }
}

/// A current-thread runtime for the blocking calls.
pub fn runtime() -> Result<Runtime, lens_pipeline::SourceError> {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| lens_pipeline::SourceError::Other(error.to_string()))
}

fn options(camera: &Camera) -> SessionOptions {
    SessionOptions::default()
        .user_agent(USER_AGENT.to_owned())
        .creds(camera.credentials.as_ref().map(credentials))
}

fn credentials(source: &lens_core::config::Credentials) -> Credentials {
    Credentials {
        username: source.username.expose().clone(),
        password: source.password.expose().clone(),
    }
}

/// Send DESCRIBE. The URL has no user info.
pub async fn describe(camera: &Camera) -> Result<Session<Described>, Failure> {
    Session::describe(camera.target.clone(), options(camera))
        .await
        .map_err(Failure::from)
}

fn media_names(session: &Session<Described>) -> Vec<&str> {
    session
        .streams()
        .iter()
        .map(retina::client::Stream::media)
        .collect()
}

/// Index of the video stream. A camera without video is an error.
pub fn video_index(session: &Session<Described>) -> Result<usize, Failure> {
    pick_video(&media_names(session))
        .ok_or_else(|| Failure::decode("the camera has no video stream"))
}

/// The video parameters of a stream, when it has any. `retina` gives no way to make them by hand,
/// so the loopback tests cover this match.
fn video_of(stream: &retina::client::Stream) -> Option<&VideoParameters> {
    match stream.parameters() {
        Some(ParametersRef::Video(video)) => Some(video),
        _ => None,
    }
}

/// What the description says about the stream at `index`.
pub fn info_at(session: &Session<Described>, index: usize) -> StreamInfo {
    let stream = &session.streams()[index];
    let video = video_of(stream);
    let ratio = video.and_then(VideoParameters::frame_rate);
    stream_info(
        stream.encoding_name(),
        video.map(VideoParameters::pixel_dimensions),
        pick_fps(stream.framerate(), ratio),
    )
}

/// The video stream of a described session. Its codec must be one that the app can decode.
fn video_session(session: Session<Described>) -> Result<VideoSession, Failure> {
    video_index(&session)
        .and_then(|index| require_supported(&session, index).map(|()| index))
        .map(|index| VideoSession { session, index })
}

fn require_supported(session: &Session<Described>, index: usize) -> Result<(), Failure> {
    let codec = codec_from_encoding_name(session.streams()[index].encoding_name());
    check_supported(&codec).map_err(Failure::from_display)
}

/// Send SETUP with TCP interleaved transport.
async fn setup(mut video: VideoSession) -> Result<VideoSession, Failure> {
    let options = SetupOptions::default()
        .transport(Transport::default())
        .frame_format(FrameFormat::MP4);
    let result = video.session.setup(video.index, options).await;
    result.map(|()| video).map_err(Failure::from)
}

/// Send PLAY and wrap the stream in a demuxer.
async fn play(video: VideoSession) -> Result<Connection, Failure> {
    let result = video.session.play(PlayOptions::default()).await;
    result
        .and_then(Session::demuxed)
        .map(|demuxed| Connection {
            demuxed,
            stream_id: video.index,
        })
        .map_err(Failure::from)
}

/// Open a playing stream: DESCRIBE, check the codec, SETUP, PLAY.
pub async fn open(camera: &Camera) -> Result<Connection, Failure> {
    describe(camera)
        .map(|described| described.and_then(video_session))
        .and_then(setup)
        .and_then(play)
        .await
}

/// Wait for the next item of the stream. The end of the stream is a lost connection.
pub async fn next_item(connection: &mut Connection) -> Result<CodecItem, Failure> {
    let item = poll_fn(|cx| Pin::new(&mut connection.demuxed).poll_next(cx)).await;
    item.map_or_else(
        || Err(Failure::from_status(None, "the stream ended")),
        |result| result.map_err(Failure::from),
    )
}

/// SPS and PPS of H.264 parameters. Other codecs give empty sets.
pub fn h264_sets(codec: &VideoParametersCodec) -> (Vec<u8>, Vec<u8>) {
    match codec {
        VideoParametersCodec::H264 { sps, pps } => (sps.to_vec(), pps.to_vec()),
        _ => (Vec::new(), Vec::new()),
    }
}

/// Take the video sample out of an item. Other items give `None`.
pub fn sample_of(connection: &Connection, item: CodecItem) -> Option<Sample> {
    let CodecItem::VideoFrame(frame) = item else {
        return None;
    };
    let stream = &connection.demuxed.streams()[connection.stream_id];
    let (sps, pps) =
        video_of(stream).map_or_else(Default::default, |video| h264_sets(video.codec_params()));
    let keyframe = frame.is_random_access_point();
    Some(Sample {
        data: frame.into_data(),
        keyframe,
        sps,
        pps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_parameter_sets_of_h264_only() {
        let h264 = VideoParametersCodec::H264 {
            sps: vec![0x67, 1].into(),
            pps: vec![0x68, 2].into(),
        };
        assert_eq!(h264_sets(&h264), (vec![0x67, 1], vec![0x68, 2]));
        assert_eq!(
            h264_sets(&VideoParametersCodec::Jpeg),
            (Vec::new(), Vec::new())
        );
    }
}
