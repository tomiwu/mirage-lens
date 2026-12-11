//! Error type of the byte conversions.

use thiserror::Error;

/// A conversion failed because the input bytes are not valid.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConvertError {
    /// The NAL length field must be 1, 2, 3 or 4 bytes.
    #[error("bad NAL length size {0}: expected 1 to 4")]
    BadLengthSize(u8),
    /// The sample ends inside a NAL length field.
    #[error("sample ends inside a NAL length field")]
    TruncatedLength,
    /// A NAL length goes past the end of the sample.
    #[error("NAL length {length} goes past the end of the sample ({available} bytes left)")]
    NalPastEnd {
        /// The length that the sample states.
        length: usize,
        /// The bytes that remain after the length field.
        available: usize,
    },
    /// A NAL unit has length zero.
    #[error("NAL unit has length zero")]
    EmptyNal,
    /// The image width or height is zero.
    #[error("image size {width}x{height} is not valid")]
    ZeroSize {
        /// The stated width.
        width: usize,
        /// The stated height.
        height: usize,
    },
    /// A stride is smaller than the row it must hold.
    #[error("{plane} stride {stride} is smaller than the row width {row}")]
    StrideTooSmall {
        /// The plane name.
        plane: &'static str,
        /// The stated stride.
        stride: usize,
        /// The width of one row in the plane.
        row: usize,
    },
    /// A plane buffer is smaller than its size needs.
    #[error("{plane} plane has {have} bytes but {need} are needed")]
    PlaneTooSmall {
        /// The plane name.
        plane: &'static str,
        /// The bytes that the size needs.
        need: usize,
        /// The bytes that the buffer has.
        have: usize,
    },
}
