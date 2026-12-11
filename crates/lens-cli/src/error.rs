//! The error type of the command line crate.

use lens_pipeline::FrameError;

/// Error of the bench and probe commands.
#[derive(Debug, thiserror::Error)]
pub enum CliError {
    /// The images folder cannot be read.
    #[error("cannot read the images folder: {0}")]
    Folder(String),
    /// The images folder holds no PNG or JPEG file.
    #[error("the images folder holds no PNG or JPEG file")]
    NoImages,
    /// One image file cannot be decoded. Only the file name is in the text.
    #[error("cannot decode image {name}: {reason}")]
    Decode {
        /// File name of the image, without its folder.
        name: String,
        /// Why the decoder failed.
        reason: String,
    },
    /// The decoded image does not fit a frame.
    #[error("bad image: {0}")]
    Frame(#[from] FrameError),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_clear() {
        let cases = [
            (
                CliError::Folder("denied".into()),
                "cannot read the images folder: denied",
            ),
            (
                CliError::NoImages,
                "the images folder holds no PNG or JPEG file",
            ),
            (
                CliError::Decode {
                    name: "a.png".into(),
                    reason: "bad".into(),
                },
                "cannot decode image a.png: bad",
            ),
            (
                CliError::Frame(FrameError::BadBufferSize {
                    expected: 3,
                    actual: 1,
                }),
                "bad image: bad RGB buffer size: expected 3 bytes, got 1",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }
}
