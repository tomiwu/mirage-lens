//! The network edge: `retina` calls. Each function here is thin. Decisions live in
//! `classify` and `describe`.

use std::future::poll_fn;
use std::pin::Pin;

use futures_util::Stream;
use lens_core::config::Camera;
use retina::client::{
    Credentials, Demuxed, Described, PlayOptions, Session, SessionOptions, SetupOptions, Transport,
};
use retina::codec::{CodecItem, FrameFormat, ParametersRef, VideoParameters, VideoParametersCodec};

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
    Ok(Session::describe(camera.target.clone(), options(camera)).await?)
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

/// What the description says about the stream at `index`.
pub fn info_at(session: &Session<Described>, index: usize) -> StreamInfo {
    let stream = &session.streams()[index];
    let video = match stream.parameters() {
        Some(ParametersRef::Video(video)) => Some(video),
        _ => None,
    };
    let size = video.map(VideoParameters::pixel_dimensions);
    let ratio = video.and_then(VideoParameters::frame_rate);
    stream_info(
        stream.encoding_name(),
        size,
        pick_fps(stream.framerate(), ratio),
    )
}

/// Fail when the app cannot decode the codec of the stream at `index`.
pub fn require_supported(session: &Session<Described>, index: usize) -> Result<(), Failure> {
    let codec = codec_from_encoding_name(session.streams()[index].encoding_name());
    check_supported(&codec).map_err(Failure::from_display)
}

/// Send SETUP (TCP interleaved) and PLAY, and wrap the stream in a demuxer.
pub async fn play(mut session: Session<Described>, index: usize) -> Result<Connection, Failure> {
    let setup = SetupOptions::default()
        .transport(Transport::default())
        .frame_format(FrameFormat::MP4);
    session.setup(index, setup).await?;
    let demuxed = session.play(PlayOptions::default()).await?.demuxed()?;
    Ok(Connection {
        demuxed,
        stream_id: index,
    })
}

/// Wait for the next item of the stream. `None` means that the stream ended.
pub async fn next_item(connection: &mut Connection) -> Option<Result<CodecItem, Failure>> {
    let item = poll_fn(|cx| Pin::new(&mut connection.demuxed).poll_next(cx)).await;
    item.map(|result| result.map_err(Failure::from))
}

fn h264_sets(connection: &Connection) -> (Vec<u8>, Vec<u8>) {
    let parameters = connection.demuxed.streams()[connection.stream_id].parameters();
    if let Some(ParametersRef::Video(video)) = parameters
        && let VideoParametersCodec::H264 { sps, pps } = video.codec_params()
    {
        return (sps.to_vec(), pps.to_vec());
    }
    (Vec::new(), Vec::new())
}

/// Take the video sample out of an item. Other items give `None`.
pub fn sample_of(connection: &Connection, item: CodecItem) -> Option<Sample> {
    let CodecItem::VideoFrame(frame) = item else {
        return None;
    };
    let (sps, pps) = h264_sets(connection);
    let keyframe = frame.is_random_access_point();
    Some(Sample {
        data: frame.into_data(),
        keyframe,
        sps,
        pps,
    })
}

/// Open a playing stream: DESCRIBE, check the codec, SETUP, PLAY.
pub async fn open(camera: &Camera) -> Result<Connection, Failure> {
    let session = describe(camera).await?;
    let index = video_index(&session)?;
    require_supported(&session, index)?;
    play(session, index).await
}
