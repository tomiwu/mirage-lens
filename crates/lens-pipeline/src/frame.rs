//! The `Frame` type.

use std::sync::Arc;

/// Error when a frame cannot be built.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FrameError {
    /// The RGB buffer does not hold exactly `width * height * 3` bytes.
    #[error("bad RGB buffer size: expected {expected} bytes, got {actual}")]
    BadBufferSize {
        /// Size that the width and height need.
        expected: u128,
        /// Size of the buffer that the caller gave.
        actual: usize,
    },
}

/// One decoded video frame in packed RGB, 8 bits per channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// Number of the frame. It grows with each frame of a source.
    pub id: u64,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel bytes, row by row, three bytes per pixel.
    pub rgb: Arc<[u8]>,
    /// Capture time in milliseconds on the clock of the pipeline.
    pub captured_ms: u64,
}

impl Frame {
    /// Build a frame. Fails when the buffer size does not match the width and height.
    pub fn new(
        id: u64,
        width: u32,
        height: u32,
        rgb: Arc<[u8]>,
        captured_ms: u64,
    ) -> Result<Self, FrameError> {
        let expected = u128::from(width) * u128::from(height) * 3;
        let actual = rgb.len();
        if expected != actual as u128 {
            return Err(FrameError::BadBufferSize { expected, actual });
        }
        Ok(Self {
            id,
            width,
            height,
            rgb,
            captured_ms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_buffer_with_right_size() {
        let frame = Frame::new(7, 2, 3, vec![0; 18].into(), 40).unwrap();
        assert_eq!(
            (frame.id, frame.width, frame.height, frame.captured_ms),
            (7, 2, 3, 40)
        );
    }

    #[test]
    fn rejects_buffer_with_wrong_size() {
        let err = Frame::new(1, 2, 2, vec![0; 11].into(), 0).unwrap_err();
        assert_eq!(
            err,
            FrameError::BadBufferSize {
                expected: 12,
                actual: 11
            }
        );
        assert_eq!(
            err.to_string(),
            "bad RGB buffer size: expected 12 bytes, got 11"
        );
    }

    #[test]
    fn rejects_huge_size_without_overflow() {
        let err = Frame::new(1, u32::MAX, u32::MAX, Vec::new().into(), 0).unwrap_err();
        assert!(matches!(err, FrameError::BadBufferSize { actual: 0, .. }));
    }
}
