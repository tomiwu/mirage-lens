//! Pure rules that turn the facts of a stream description into a `StreamInfo`.

use crate::stream::{StreamInfo, codec_from_encoding_name};

/// Build the stream info. A size with a zero side counts as unknown.
pub fn stream_info(encoding: &str, size: Option<(u32, u32)>, fps: Option<f32>) -> StreamInfo {
    let size = size.filter(|&(width, height)| width > 0 && height > 0);
    StreamInfo {
        codec: codec_from_encoding_name(encoding),
        width: size.map(|(width, _)| width),
        height: size.map(|(_, height)| height),
        fps,
    }
}

/// The frame rate: the value of the SDP first, then the ratio from the parameter sets.
/// A rate that is not a positive number counts as unknown.
// The rate is a small positive ratio, so the cast to `f32` loses nothing that matters.
#[allow(clippy::cast_possible_truncation)]
pub fn pick_fps(sdp: Option<f32>, ratio: Option<(u32, u32)>) -> Option<f32> {
    let from_ratio = ratio
        .filter(|&(_, den)| den > 0)
        .map(|(num, den)| (f64::from(num) / f64::from(den)) as f32);
    sdp.or(from_ratio)
        .filter(|fps| fps.is_finite() && *fps > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::Codec;

    #[test]
    fn builds_info_with_size_and_rate() {
        let info = stream_info("H264", Some((1920, 1080)), Some(25.0));
        assert_eq!(info.codec, Codec::H264);
        assert_eq!((info.width, info.height), (Some(1920), Some(1080)));
        assert_eq!(info.fps, Some(25.0));
    }

    #[test]
    fn treats_a_zero_side_as_unknown_size() {
        for size in [Some((0, 1080)), Some((1920, 0)), None] {
            let info = stream_info("h265", size, None);
            assert_eq!(info.codec, Codec::H265);
            assert_eq!((info.width, info.height, info.fps), (None, None, None));
        }
    }

    #[test]
    fn picks_the_frame_rate() {
        let cases = [
            (Some(30.0), Some((25, 1)), Some(30.0)),
            (None, Some((25, 1)), Some(25.0)),
            (None, Some((30_000, 1_001)), Some(30_000.0 / 1_001.0)),
            (None, Some((25, 0)), None),
            (Some(0.0), None, None),
            (Some(f32::NAN), None, None),
            (None, None, None),
        ];
        for (sdp, ratio, expected) in cases {
            assert_eq!(pick_fps(sdp, ratio), expected, "{sdp:?} {ratio:?}");
        }
    }
}
