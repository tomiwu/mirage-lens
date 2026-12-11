//! Convert planar YUV 4:2:0 to packed RGB. BT.601, limited range, integer math.

use crate::error::ConvertError;

/// The three planes of an image with their strides.
struct Planes<'a> {
    y: &'a [u8],
    u: &'a [u8],
    v: &'a [u8],
    strides: (usize, usize, usize),
}

impl Planes<'_> {
    /// Append the RGB pixels of one row.
    fn push_row(&self, out: &mut Vec<u8>, row: usize, width: usize) {
        let y_row = row * self.strides.0;
        let chroma_row = (row / 2) * self.strides.1;
        let v_row = (row / 2) * self.strides.2;
        for col in 0..width {
            let rgb = yuv_to_rgb(
                self.y[y_row + col],
                self.u[chroma_row + col / 2],
                self.v[v_row + col / 2],
            );
            out.extend_from_slice(&rgb);
        }
    }
}

/// Convert one pixel.
fn yuv_to_rgb(y: u8, u: u8, v: u8) -> [u8; 3] {
    let luma = 298 * (i32::from(y) - 16);
    let blue_diff = i32::from(u) - 128;
    let red_diff = i32::from(v) - 128;
    let red = (luma + 409 * red_diff + 128) >> 8;
    let green = (luma - 100 * blue_diff - 208 * red_diff + 128) >> 8;
    let blue = (luma + 516 * blue_diff + 128) >> 8;
    [clamp_byte(red), clamp_byte(green), clamp_byte(blue)]
}

fn clamp_byte(value: i32) -> u8 {
    u8::try_from(value.clamp(0, 255)).unwrap_or(u8::MAX)
}

fn check_size(width: usize, height: usize) -> Result<(), ConvertError> {
    if width == 0 || height == 0 {
        return Err(ConvertError::ZeroSize { width, height });
    }
    Ok(())
}

/// Check that a plane holds `rows` rows of `row` bytes with the given stride.
fn check_plane(
    plane: &'static str,
    data: &[u8],
    stride: usize,
    row: usize,
    rows: usize,
) -> Result<(), ConvertError> {
    if stride < row {
        return Err(ConvertError::StrideTooSmall { plane, stride, row });
    }
    let need = stride.saturating_mul(rows - 1).saturating_add(row);
    if data.len() < need {
        return Err(ConvertError::PlaneTooSmall {
            plane,
            need,
            have: data.len(),
        });
    }
    Ok(())
}

fn check_planes(planes: &Planes<'_>, width: usize, height: usize) -> Result<(), ConvertError> {
    let (chroma_w, chroma_h) = (width.div_ceil(2), height.div_ceil(2));
    check_plane("Y", planes.y, planes.strides.0, width, height)?;
    check_plane("U", planes.u, planes.strides.1, chroma_w, chroma_h)?;
    check_plane("V", planes.v, planes.strides.2, chroma_w, chroma_h)
}

/// Convert YUV 4:2:0 planes to packed RGB (3 bytes per pixel, row by row).
///
/// The strides may be larger than the row width. The width and height may be odd.
pub fn yuv420_to_rgb(
    y: &[u8],
    u: &[u8],
    v: &[u8],
    strides: (usize, usize, usize),
    width: usize,
    height: usize,
) -> Result<Vec<u8>, ConvertError> {
    check_size(width, height)?;
    let planes = Planes { y, u, v, strides };
    check_planes(&planes, width, height)?;
    let mut out = Vec::with_capacity(width * height * 3);
    for row in 0..height {
        planes.push_row(&mut out, row, width);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u8; 3] = [0, 0, 0];
    const WHITE: [u8; 3] = [255, 255, 255];
    const GREY: [u8; 3] = [128, 128, 128];
    const RED: [u8; 3] = [255, 0, 0];

    /// Y, U, V of black, white, grey and red in BT.601 limited range.
    const PIXELS: [(u8, u8, u8); 4] = [
        (16, 128, 128),
        (235, 128, 128),
        (126, 128, 128),
        (81, 90, 240),
    ];

    #[test]
    fn converts_known_pixels() {
        let cases = [
            (PIXELS[0], BLACK),
            (PIXELS[1], WHITE),
            (PIXELS[2], GREY),
            (PIXELS[3], RED),
        ];
        for ((y, u, v), expected) in cases {
            assert_eq!(yuv_to_rgb(y, u, v), expected, "yuv {y} {u} {v}");
        }
    }

    #[test]
    fn clamps_out_of_range_values() {
        assert_eq!(yuv_to_rgb(0, 128, 128), BLACK);
        assert_eq!(yuv_to_rgb(255, 128, 128), WHITE);
    }

    /// A 4x2 image: each 2x2 block shares one chroma sample.
    /// The left block is neutral: black on the top row, white on the bottom row.
    /// The right block is red.
    #[test]
    fn converts_a_4x2_image() {
        let y = [16, 16, 81, 81, 235, 235, 81, 81];
        let u = [128, 90];
        let v = [128, 240];
        let out = yuv420_to_rgb(&y, &u, &v, (4, 2, 2), 4, 2).unwrap();
        let expected = [BLACK, BLACK, RED, RED, WHITE, WHITE, RED, RED].concat();
        assert_eq!(out, expected);
    }

    #[test]
    fn converts_one_pixel_per_known_color() {
        for ((y, u, v), expected) in PIXELS.into_iter().zip([BLACK, WHITE, GREY, RED]) {
            let out = yuv420_to_rgb(&[y], &[u], &[v], (1, 1, 1), 1, 1).unwrap();
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn ignores_stride_padding() {
        // Width 2, height 2, strides 4 and 3. Padding bytes are 0xFF and must not show.
        let y = [16, 235, 0xFF, 0xFF, 235, 16, 0xFF, 0xFF];
        let u = [128, 0xFF, 0xFF];
        let v = [128, 0xFF, 0xFF];
        let out = yuv420_to_rgb(&y, &u, &v, (4, 3, 3), 2, 2).unwrap();
        let expected = [BLACK, WHITE, WHITE, BLACK].concat();
        assert_eq!(out, expected);
    }

    #[test]
    fn handles_odd_sizes() {
        // 3x3 image: chroma is 2x2.
        let y = [16; 9];
        let u = [128; 4];
        let v = [128; 4];
        let out = yuv420_to_rgb(&y, &u, &v, (3, 2, 2), 3, 3).unwrap();
        assert_eq!(out, [0_u8; 27]);
    }

    #[test]
    fn last_row_may_lack_stride_padding() {
        let y = [16, 16, 0xFF, 16, 16];
        let out = yuv420_to_rgb(&y, &[128], &[128], (3, 1, 1), 2, 2).unwrap();
        assert_eq!(out, [0_u8; 12]);
    }

    #[test]
    fn rejects_zero_size() {
        let err = yuv420_to_rgb(&[], &[], &[], (0, 0, 0), 0, 2).unwrap_err();
        assert_eq!(
            err,
            ConvertError::ZeroSize {
                width: 0,
                height: 2
            }
        );
        let err = yuv420_to_rgb(&[], &[], &[], (0, 0, 0), 2, 0).unwrap_err();
        assert_eq!(
            err,
            ConvertError::ZeroSize {
                width: 2,
                height: 0
            }
        );
    }

    #[test]
    fn rejects_small_planes() {
        let y = [0_u8; 4];
        let u = [0_u8; 1];
        let cases = [
            (&y[..3], &u[..], &u[..], "Y", 4, 3),
            (&y[..], &u[..0], &u[..], "U", 1, 0),
            (&y[..], &u[..], &u[..0], "V", 1, 0),
        ];
        for (py, pu, pv, plane, need, have) in cases {
            let err = yuv420_to_rgb(py, pu, pv, (2, 1, 1), 2, 2).unwrap_err();
            assert_eq!(err, ConvertError::PlaneTooSmall { plane, need, have });
        }
    }

    #[test]
    fn rejects_stride_smaller_than_width() {
        let err = yuv420_to_rgb(&[0; 4], &[0; 1], &[0; 1], (1, 1, 1), 2, 2).unwrap_err();
        assert_eq!(
            err,
            ConvertError::StrideTooSmall {
                plane: "Y",
                stride: 1,
                row: 2
            }
        );
    }
}
