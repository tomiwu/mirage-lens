//! RTSP source of mirage-lens: pure helpers.
//!
//! This crate holds the logic that needs no network: the retry policy, the stream info, the
//! conversion from length-prefixed NAL units to Annex B, and the conversion from YUV to RGB.
//! The network code comes later.

pub mod annexb;
pub mod error;
pub mod retry;
pub mod stream;
pub mod yuv;

pub use annexb::avcc_to_annexb;
pub use error::ConvertError;
pub use retry::{Decision, Event, GiveUpReason, RetryPolicy};
pub use stream::{Codec, StreamInfo, UnsupportedCodec, check_supported, codec_from_encoding_name};
pub use yuv::yuv420_to_rgb;
