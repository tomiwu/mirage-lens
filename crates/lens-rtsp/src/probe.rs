//! `probe`: read the stream description with one login try.

use lens_core::config::Camera;
use lens_pipeline::SourceError;
use tokio::runtime::Builder;

use crate::classify::Failure;
use crate::net;
use crate::stream::StreamInfo;

/// Send DESCRIBE once and read codec, size and frame rate from the answer.
///
/// It makes one connection and one login try. It sends no SETUP and no PLAY, because the
/// description holds what the probe needs. The size is `None` when the description has no
/// parameter sets. The connection closes when the function returns.
pub fn probe(camera: &Camera) -> Result<StreamInfo, SourceError> {
    let runtime = Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| SourceError::Other(error.to_string()))?;
    runtime
        .block_on(describe_info(camera))
        .map_err(Failure::into_error)
}

async fn describe_info(camera: &Camera) -> Result<StreamInfo, Failure> {
    let session = net::describe(camera).await?;
    let index = net::video_index(&session)?;
    Ok(net::info_at(&session, index))
}
