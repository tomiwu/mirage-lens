//! RTSP source of mirage-lens.
//!
//! The pure logic sits in `retry`, `classify`, `describe`, `driver`, `annexb`, `yuv` and `stream`.
//! The network edge (`net`, `probe`, `source`, `h264`) is thin. The camera is read-only: see `net`
//! for the RTSP methods that the client sends and for the rule.

pub mod annexb;
pub mod classify;
pub mod describe;
pub mod driver;
pub mod error;
pub mod fakes;
#[cfg(feature = "h264")]
pub mod h264;
pub mod net;
pub mod probe;
pub mod retry;
#[cfg(feature = "h264")]
pub mod source;
pub mod stop;
pub mod stream;
pub mod wait;
pub mod yuv;

pub use annexb::avcc_to_annexb;
pub use error::ConvertError;
pub use probe::probe;
pub use retry::{Decision, Event, GiveUpReason, RetryPolicy};
#[cfg(feature = "h264")]
pub use source::RtspSource;
pub use stream::{Codec, StreamInfo, UnsupportedCodec, check_supported, codec_from_encoding_name};
pub use wait::{StopWaiter, ThreadWaiter, Waiter};
pub use yuv::yuv420_to_rgb;
