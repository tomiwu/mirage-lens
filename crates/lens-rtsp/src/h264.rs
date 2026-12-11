//! H.264 decoding with `openh264`. A thin edge: the logic is in `yuv420_to_rgb`.

use openh264::decoder::Decoder;
use openh264::formats::YUVSource;

use crate::classify::Failure;
use crate::driver::Picture;
use crate::yuv::yuv420_to_rgb;

/// An H.264 decoder.
pub struct H264Decoder {
    inner: Decoder,
}

impl std::fmt::Debug for H264Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("H264Decoder")
    }
}

impl H264Decoder {
    /// Make a decoder.
    pub fn new() -> Result<Self, Failure> {
        Decoder::new()
            .map(|inner| Self { inner })
            .map_err(Failure::from_display)
    }

    /// Decode one Annex B access unit. `Ok(None)` means that no picture came out yet.
    pub fn decode(&mut self, annexb: &[u8]) -> Result<Option<Picture>, Failure> {
        self.inner
            .decode(annexb)
            .map_err(Failure::from_display)
            .and_then(|decoded| decoded.map(|yuv| to_picture(&yuv)).transpose())
    }
}

fn to_picture(yuv: &impl YUVSource) -> Result<Picture, Failure> {
    let (width, height) = yuv.dimensions();
    yuv420_to_rgb(yuv.y(), yuv.u(), yuv.v(), yuv.strides(), width, height)
        .map_err(Failure::from_display)
        .and_then(|rgb| Picture::new(width, height, rgb))
}
