//! Convert length-prefixed NAL units (AVCC, what `retina` gives) to Annex B.

use crate::error::ConvertError;

const START_CODE: [u8; 4] = [0, 0, 0, 1];

/// Convert a length-prefixed sample to Annex B. A keyframe gets the SPS and PPS first.
pub fn avcc_to_annexb(
    sample: &[u8],
    length_size: u8,
    sps: &[u8],
    pps: &[u8],
    keyframe: bool,
) -> Result<Vec<u8>, ConvertError> {
    if !(1..=4).contains(&length_size) {
        return Err(ConvertError::BadLengthSize(length_size));
    }
    let mut out = Vec::with_capacity(sample.len() + sps.len() + pps.len() + 8);
    if keyframe {
        push_nal(&mut out, sps);
        push_nal(&mut out, pps);
    }
    append_nals(&mut out, sample, usize::from(length_size))?;
    Ok(out)
}

fn push_nal(out: &mut Vec<u8>, nal: &[u8]) {
    out.extend_from_slice(&START_CODE);
    out.extend_from_slice(nal);
}

fn append_nals(out: &mut Vec<u8>, mut rest: &[u8], length_size: usize) -> Result<(), ConvertError> {
    while !rest.is_empty() {
        let (nal, tail) = split_nal(rest, length_size)?;
        push_nal(out, nal);
        rest = tail;
    }
    Ok(())
}

/// Split one NAL unit off the front. Return the NAL and the bytes after it.
fn split_nal(data: &[u8], length_size: usize) -> Result<(&[u8], &[u8]), ConvertError> {
    let (prefix, rest) = data
        .split_at_checked(length_size)
        .ok_or(ConvertError::TruncatedLength)?;
    let length = prefix
        .iter()
        .fold(0_usize, |acc, &byte| (acc << 8) | usize::from(byte));
    let (nal, tail) = rest
        .split_at_checked(length)
        .ok_or(ConvertError::NalPastEnd {
            length,
            available: rest.len(),
        })?;
    if nal.is_empty() {
        return Err(ConvertError::EmptyNal);
    }
    Ok((nal, tail))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPS: [u8; 3] = [0x67, 0x42, 0x00];
    const PPS: [u8; 2] = [0x68, 0xCE];

    #[test]
    fn converts_two_nals_with_four_byte_lengths() {
        let sample = [0, 0, 0, 3, 0x65, 0xAA, 0xBB, 0, 0, 0, 2, 0x41, 0xCC];
        let out = avcc_to_annexb(&sample, 4, &SPS, &PPS, false).unwrap();
        assert_eq!(out, [0, 0, 0, 1, 0x65, 0xAA, 0xBB, 0, 0, 0, 1, 0x41, 0xCC]);
    }

    #[test]
    fn keyframe_gets_sps_and_pps_first() {
        let sample = [0, 0, 0, 2, 0x65, 0xAA];
        let out = avcc_to_annexb(&sample, 4, &SPS, &PPS, true).unwrap();
        let expected = [
            [0, 0, 0, 1, 0x67, 0x42, 0x00].as_slice(),
            &[0, 0, 0, 1, 0x68, 0xCE],
            &[0, 0, 0, 1, 0x65, 0xAA],
        ]
        .concat();
        assert_eq!(out, expected);
    }

    #[test]
    fn length_sizes_one_two_three_and_four_work() {
        let cases: [(u8, Vec<u8>); 4] = [
            (1, vec![2, 0x41, 0x01]),
            (2, vec![0, 2, 0x41, 0x01]),
            (3, vec![0, 0, 2, 0x41, 0x01]),
            (4, vec![0, 0, 0, 2, 0x41, 0x01]),
        ];
        for (length_size, sample) in cases {
            let out = avcc_to_annexb(&sample, length_size, &SPS, &PPS, false).unwrap();
            assert_eq!(out, [0, 0, 0, 1, 0x41, 0x01], "length size {length_size}");
        }
    }

    #[test]
    fn two_byte_length_is_big_endian() {
        let mut sample = vec![1, 0];
        sample.extend(std::iter::repeat_n(7_u8, 256));
        let out = avcc_to_annexb(&sample, 2, &SPS, &PPS, false).unwrap();
        assert_eq!(out.len(), 4 + 256);
    }

    #[test]
    fn empty_sample_gives_empty_output() {
        assert_eq!(avcc_to_annexb(&[], 4, &SPS, &PPS, false), Ok(Vec::new()));
    }

    #[test]
    fn rejects_length_past_the_buffer() {
        let sample = [0, 0, 0, 9, 0x65, 0xAA];
        let err = avcc_to_annexb(&sample, 4, &SPS, &PPS, false).unwrap_err();
        assert_eq!(
            err,
            ConvertError::NalPastEnd {
                length: 9,
                available: 2
            }
        );
    }

    #[test]
    fn rejects_sample_that_ends_inside_a_length() {
        let err = avcc_to_annexb(&[0, 0], 4, &SPS, &PPS, false).unwrap_err();
        assert_eq!(err, ConvertError::TruncatedLength);
    }

    #[test]
    fn rejects_zero_length_nal() {
        let err = avcc_to_annexb(&[0, 0, 0, 0], 4, &SPS, &PPS, false).unwrap_err();
        assert_eq!(err, ConvertError::EmptyNal);
    }

    #[test]
    fn rejects_bad_length_size() {
        for length_size in [0, 5] {
            let err = avcc_to_annexb(&[1, 2], length_size, &SPS, &PPS, false).unwrap_err();
            assert_eq!(err, ConvertError::BadLengthSize(length_size));
        }
    }
}
