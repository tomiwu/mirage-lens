//! H.264 decoding with `openh264`. A thin edge: the logic is in `yuv420_to_rgb`.

use openh264::decoder::Decoder;
use openh264::formats::YUVSource;

use crate::classify::Failure;
use crate::yuv::yuv420_to_rgb;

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
        let inner = Decoder::new().map_err(Failure::from_display)?;
        Ok(Self { inner })
    }

    /// Decode one Annex B access unit. `Ok(None)` means that no picture came out yet.
    pub fn decode(&mut self, annexb: &[u8]) -> Result<Option<Picture>, Failure> {
        let decoded = self.inner.decode(annexb).map_err(Failure::from_display)?;
        decoded.map(|yuv| to_picture(&yuv)).transpose()
    }
}

fn to_picture(yuv: &impl YUVSource) -> Result<Picture, Failure> {
    let (width, height) = yuv.dimensions();
    let rgb = yuv420_to_rgb(yuv.y(), yuv.u(), yuv.v(), yuv.strides(), width, height)
        .map_err(Failure::from_display)?;
    Ok(Picture {
        width: u32::try_from(width).map_err(Failure::from_display)?,
        height: u32::try_from(height).map_err(Failure::from_display)?,
        rgb,
    })
}
