//! `probe`: read the stream description with one login try.

use lens_core::config::Camera;
use lens_pipeline::SourceError;

use crate::classify::Failure;
use crate::net;
use crate::stream::StreamInfo;

/// Send DESCRIBE once and read codec, size and frame rate from the answer.
///
/// It makes one connection and one login try. It sends no SETUP and no PLAY, because the
/// description holds what the probe needs. The size is `None` when the description has no
/// parameter sets. The connection closes when the function returns.
pub fn probe(camera: &Camera) -> Result<StreamInfo, SourceError> {
    net::runtime().and_then(|runtime| {
        runtime
            .block_on(describe_info(camera))
            .map_err(Failure::into_error)
    })
}

/// The session closes in this function, so inside the runtime.
async fn describe_info(camera: &Camera) -> Result<StreamInfo, Failure> {
    let described = net::describe(camera).await;
    described
        .and_then(|session| net::video_index(&session).map(|index| net::info_at(&session, index)))
}
