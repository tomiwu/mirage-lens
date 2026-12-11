//! Stream codec and stream info.

use std::fmt;

use thiserror::Error;

/// The video codec of a stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Codec {
    /// H.264 (AVC).
    H264,
    /// H.265 (HEVC).
    H265,
    /// Motion JPEG.
    Mjpeg,
    /// Any other codec, with the name that the camera gave.
    Other(String),
}

impl Codec {
    /// The display name. Only `Other` carries its own text.
    fn label(&self) -> &str {
        match self {
            Self::Other(name) => name,
            known => known.fixed_label(),
        }
    }

    /// The display name of a codec that has a fixed name.
    fn fixed_label(&self) -> &'static str {
        match self {
            Self::H264 => "H.264",
            Self::H265 => "H.265",
            _ => "MJPEG",
        }
    }
}

impl fmt::Display for Codec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// The encoding names that map to a known codec.
const KNOWN_NAMES: [(&str, Codec); 3] = [
    ("H264", Codec::H264),
    ("H265", Codec::H265),
    ("JPEG", Codec::Mjpeg),
];

/// Map an RTSP encoding name (case-insensitive) to a codec.
pub fn codec_from_encoding_name(name: &str) -> Codec {
    KNOWN_NAMES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(name))
        .map_or_else(|| Codec::Other(name.to_owned()), |(_, codec)| codec.clone())
}

/// What the camera says about its stream.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamInfo {
    /// The video codec.
    pub codec: Codec,
    /// The picture width in pixels, when known.
    pub width: Option<u32>,
    /// The picture height in pixels, when known.
    pub height: Option<u32>,
    /// The frame rate, when known.
    pub fps: Option<f32>,
}

impl StreamInfo {
    fn size_text(&self) -> String {
        match (self.width, self.height) {
            (Some(width), Some(height)) => format!("{width}x{height}"),
            _ => "unknown size".to_owned(),
        }
    }

    fn fps_text(&self) -> String {
        self.fps
            .map_or_else(|| "unknown fps".to_owned(), |fps| format!("{fps:.1} fps"))
    }
}

impl fmt::Display for StreamInfo {
    /// One line. It holds no URL and no credential.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.codec, self.size_text(), self.fps_text())
    }
}

/// The app cannot decode this codec.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UnsupportedCodec {
    /// H.265 comes in a later issue.
    #[error("H.265 is not supported yet. See issue #19.")]
    H265,
    /// Motion JPEG has no decoder.
    #[error("MJPEG is not supported.")]
    Mjpeg,
    /// Any other codec.
    #[error("Codec {0} is not supported.")]
    Other(String),
}

/// Return an error when the app cannot decode the codec.
pub fn check_supported(codec: &Codec) -> Result<(), UnsupportedCodec> {
    match codec {
        Codec::H264 => Ok(()),
        other => Err(unsupported(other)),
    }
}

/// Name the reason why a codec has no decoder.
fn unsupported(codec: &Codec) -> UnsupportedCodec {
    match codec {
        Codec::H265 => UnsupportedCodec::H265,
        Codec::Mjpeg => UnsupportedCodec::Mjpeg,
        other => UnsupportedCodec::Other(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_encoding_names_without_case() {
        let cases = [
            ("H264", Codec::H264),
            ("h264", Codec::H264),
            ("H265", Codec::H265),
            ("h265", Codec::H265),
            ("JPEG", Codec::Mjpeg),
            ("jpeg", Codec::Mjpeg),
            ("pcmu", Codec::Other("pcmu".to_owned())),
        ];
        for (name, expected) in cases {
            assert_eq!(codec_from_encoding_name(name), expected, "name {name}");
        }
    }

    #[test]
    fn displays_known_stream_on_one_line() {
        let info = StreamInfo {
            codec: Codec::H264,
            width: Some(1920),
            height: Some(1080),
            fps: Some(25.0),
        };
        assert_eq!(info.to_string(), "H.264 1920x1080 25.0 fps");
    }

    #[test]
    fn displays_unknown_fields() {
        let info = StreamInfo {
            codec: Codec::H265,
            width: Some(640),
            height: None,
            fps: None,
        };
        assert_eq!(info.to_string(), "H.265 unknown size unknown fps");
    }

    #[test]
    fn display_has_no_url() {
        let codecs = [
            Codec::H264,
            Codec::H265,
            Codec::Mjpeg,
            Codec::Other("x".to_owned()),
        ];
        for codec in codecs {
            let info = StreamInfo {
                codec,
                width: Some(1),
                height: Some(1),
                fps: Some(1.0),
            };
            let text = info.to_string();
            assert!(!text.contains("rtsp://"), "text {text}");
            assert!(!text.contains('\n'), "text {text}");
        }
    }

    #[test]
    fn codec_display_names() {
        assert_eq!(Codec::Mjpeg.to_string(), "MJPEG");
        assert_eq!(Codec::Other("opus".to_owned()).to_string(), "opus");
    }

    #[test]
    fn h264_is_supported() {
        assert_eq!(check_supported(&Codec::H264), Ok(()));
    }

    #[test]
    fn unsupported_codecs_have_clear_text() {
        let h265 = check_supported(&Codec::H265).unwrap_err();
        assert_eq!(
            h265.to_string(),
            "H.265 is not supported yet. See issue #19."
        );
        let mjpeg = check_supported(&Codec::Mjpeg).unwrap_err();
        assert_eq!(mjpeg.to_string(), "MJPEG is not supported.");
        let other = check_supported(&Codec::Other("opus".to_owned())).unwrap_err();
        assert_eq!(other.to_string(), "Codec opus is not supported.");
    }
}
