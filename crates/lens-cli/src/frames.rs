//! Load the image files of a folder as frames. This is the thin edge of the bench.

use std::path::{Path, PathBuf};

use image::DynamicImage;
use lens_pipeline::Frame;

use crate::error::CliError;

/// The file extensions that the bench reads, in lower case.
const EXTENSIONS: [&str; 3] = ["png", "jpg", "jpeg"];

/// True when the file name ends in a PNG or JPEG extension. The case does not matter.
pub fn is_image_name(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        })
}

/// Convert a decoded image to a frame in packed RGB. The capture time is zero.
pub fn frame_from_image(id: u64, image: DynamicImage) -> Result<Frame, CliError> {
    let rgb = image.into_rgb8();
    let (width, height) = rgb.dimensions();
    Ok(Frame::new(id, width, height, rgb.into_raw().into(), 0)?)
}

/// The image files of `dir`, sorted by path.
fn image_paths(dir: &Path) -> Result<Vec<PathBuf>, CliError> {
    let folder = |error: std::io::Error| CliError::Folder(error.to_string());
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(folder)? {
        paths.push(entry.map_err(folder)?.path());
    }
    paths.retain(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(is_image_name)
    });
    paths.sort();
    Ok(paths)
}

/// Decode one file. The error holds the file name and not the folder.
fn decode_file(id: u64, path: &Path) -> Result<Frame, CliError> {
    let image = image::open(path).map_err(|error| CliError::Decode {
        name: path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default(),
        reason: error.to_string(),
    })?;
    frame_from_image(id, image)
}

/// Read every PNG and JPEG file of `dir` as a frame. Frame ids count from 1 in the order of the
/// file names.
pub fn load_frames(dir: &Path) -> Result<Vec<Frame>, CliError> {
    let paths = image_paths(dir)?;
    if paths.is_empty() {
        return Err(CliError::NoImages);
    }
    (1..)
        .zip(&paths)
        .map(|(id, path)| decode_file(id, path))
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A fresh empty folder in the temp directory.
    pub(crate) fn temp_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("mirage-lens-cli-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Write a small generated PNG: a 3 x 2 gradient.
    pub(crate) fn write_png(path: &Path) {
        let image = image::RgbImage::from_fn(3, 2, |x, y| {
            image::Rgb([
                u8::try_from(x * 50).unwrap(),
                u8::try_from(y * 100).unwrap(),
                7,
            ])
        });
        image.save(path).unwrap();
    }

    #[test]
    fn knows_image_names() {
        let cases = [
            ("a.png", true),
            ("a.PNG", true),
            ("a.jpg", true),
            ("a.JPeG", true),
            ("a.txt", false),
            ("png", false),
            ("", false),
        ];
        for (name, expected) in cases {
            assert_eq!(is_image_name(name), expected, "{name}");
        }
    }

    #[test]
    fn converts_an_image_to_packed_rgb() {
        let image = image::RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 200]));
        let frame = frame_from_image(9, DynamicImage::ImageRgba8(image)).unwrap();
        assert_eq!((frame.id, frame.width, frame.height), (9, 2, 1));
        assert_eq!(&*frame.rgb, &[1, 2, 3, 1, 2, 3]);
    }

    #[test]
    fn loads_png_and_jpeg_files_in_name_order_and_skips_other_files() {
        let dir = temp_dir("load");
        write_png(&dir.join("b.png"));
        let jpeg = image::RgbImage::from_pixel(4, 4, image::Rgb([200, 100, 50]));
        jpeg.save(dir.join("a.jpg")).unwrap();
        std::fs::write(dir.join("notes.txt"), "not an image").unwrap();
        let frames = load_frames(&dir).unwrap();
        let sizes: Vec<_> = frames.iter().map(|f| (f.id, f.width, f.height)).collect();
        assert_eq!(sizes, vec![(1, 4, 4), (2, 3, 2)]);
        assert_eq!(&frames[1].rgb[..3], &[0, 0, 7]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_without_images_is_an_error() {
        let dir = temp_dir("empty");
        assert!(matches!(load_frames(&dir), Err(CliError::NoImages)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let dir = temp_dir("missing").join("none");
        assert!(matches!(load_frames(&dir), Err(CliError::Folder(_))));
    }

    #[test]
    fn a_broken_image_names_the_file_and_not_the_folder() {
        let dir = temp_dir("broken");
        std::fs::write(dir.join("bad.png"), "not a png").unwrap();
        let error = load_frames(&dir).unwrap_err();
        let text = error.to_string();
        assert!(text.starts_with("cannot decode image bad.png: "), "{text}");
        assert!(!text.contains("mirage-lens-cli"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_empty_image_is_not_a_frame_error() {
        let frame = frame_from_image(1, DynamicImage::new_rgb8(0, 0)).unwrap();
        assert_eq!(frame.rgb.len(), 0);
    }
}
