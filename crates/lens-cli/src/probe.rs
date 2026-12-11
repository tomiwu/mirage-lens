//! The output of `probe-rtsp`.

use lens_rtsp::{StreamInfo, check_supported};

/// Text for a value that the camera did not give.
const UNKNOWN: &str = "unknown";

/// Text of the size: `<width>x<height>`, or `unknown`.
fn size_text(info: &StreamInfo) -> String {
    info.width.zip(info.height).map_or_else(
        || UNKNOWN.to_owned(),
        |(width, height)| format!("{width}x{height}"),
    )
}

/// Text of the frame rate, or `unknown`.
fn fps_text(info: &StreamInfo) -> String {
    info.fps
        .map_or_else(|| UNKNOWN.to_owned(), |fps| format!("{fps:.1}"))
}

/// Text of the decoder check: `yes`, or `no` with the reason.
fn decoder_text(info: &StreamInfo) -> String {
    check_supported(&info.codec).map_or_else(|error| format!("no ({error})"), |()| "yes".to_owned())
}

/// Render the stream info as four lines. `StreamInfo` holds no URL and no credential, so the
/// text holds none.
pub fn render_probe(info: &StreamInfo) -> String {
    format!(
        "codec: {}\nsize: {}\nfps: {}\ndecodable: {}\n",
        info.codec,
        size_text(info),
        fps_text(info),
        decoder_text(info)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_rtsp::Codec;

    fn info(codec: Codec, size: Option<(u32, u32)>, fps: Option<f32>) -> StreamInfo {
        StreamInfo {
            codec,
            width: size.map(|(width, _)| width),
            height: size.map(|(_, height)| height),
            fps,
        }
    }

    #[test]
    fn prints_a_full_h264_stream() {
        let text = render_probe(&info(Codec::H264, Some((1920, 1080)), Some(25.0)));
        assert_eq!(
            text,
            "codec: H.264\nsize: 1920x1080\nfps: 25.0\ndecodable: yes\n"
        );
    }

    #[test]
    fn prints_unknown_values_and_the_reason_for_an_unsupported_codec() {
        let text = render_probe(&info(Codec::H265, None, None));
        assert_eq!(
            text,
            "codec: H.265\nsize: unknown\nfps: unknown\n\
             decodable: no (H.265 is not supported yet. See issue #19.)\n"
        );
    }

    #[test]
    fn the_text_has_no_url_and_no_user_info() {
        let cases = [
            info(Codec::H264, Some((640, 480)), Some(30.0)),
            info(Codec::Mjpeg, None, None),
            info(Codec::Other("X-ODD".into()), Some((1, 1)), Some(0.5)),
        ];
        for case in cases {
            let text = render_probe(&case);
            assert!(!text.contains("rtsp://"), "{text}");
            assert!(!text.contains('@'), "{text}");
        }
    }
}
