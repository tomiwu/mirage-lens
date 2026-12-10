//! Typed output of Mirage.
//!
//! All coordinates use the 0-1000 scale of the model. Nothing here divides by the frame size.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::parse::ParseError;

/// A box in 0-1000 scale: top-left corner `(x1, y1)`, bottom-right corner `(x2, y2)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x1: f32,
    /// Top edge.
    pub y1: f32,
    /// Right edge.
    pub x2: f32,
    /// Bottom edge.
    pub y2: f32,
}

/// A point in 0-1000 scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Horizontal position.
    pub x: f32,
    /// Vertical position.
    pub y: f32,
}

/// A closed shape made of points in 0-1000 scale.
#[derive(Debug, Clone, PartialEq)]
pub struct Polygon(pub Vec<Point>);

/// One run of foreground pixels in one row of a bitmap mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Row of the run, counted from the top.
    pub row: u32,
    /// First column of the run.
    pub x_start: u32,
    /// Column after the last column of the run.
    pub x_end: u32,
}

/// A bitmap mask in COCO run-length encoding.
///
/// The runs alternate background and foreground and start with background. The pixel order is
/// column-major: pixel `p` is in column `p / height` and in row `p % height`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rle {
    /// Height of the bitmap in pixels.
    pub height: u32,
    /// Width of the bitmap in pixels.
    pub width: u32,
    /// Lengths of the runs.
    pub counts: Vec<u32>,
}

impl Rle {
    /// Check that the sum of the runs is `height * width`.
    pub fn validate(&self) -> Result<(), ParseError> {
        let expected = u64::from(self.height) * u64::from(self.width);
        let actual: u64 = self.counts.iter().map(|&n| u64::from(n)).sum();
        if expected == actual {
            Ok(())
        } else {
            Err(ParseError::BadRle { expected, actual })
        }
    }

    /// Return the foreground runs of each row, sorted by row and then by start column.
    ///
    /// Runs after the last pixel of the bitmap are ignored.
    pub fn spans(&self) -> Vec<Span> {
        let height = u64::from(self.height);
        let mut pixels: Vec<(u32, u32)> = self
            .foreground_pixels()
            .map(|p| (clamp(p % height), clamp(p / height)))
            .collect();
        pixels.sort_unstable();
        pixels.into_iter().fold(Vec::new(), add_pixel)
    }

    /// Return the column-major index of each foreground pixel inside the bitmap.
    fn foreground_pixels(&self) -> impl Iterator<Item = u64> {
        let total = u64::from(self.height) * u64::from(self.width);
        let runs = self.counts.iter().scan(0_u64, move |position, &count| {
            let start = *position;
            *position += u64::from(count);
            Some(start..(*position).min(total))
        });
        runs.skip(1).step_by(2).flatten()
    }
}

/// Convert to `u32`. A value that is too large becomes `u32::MAX`.
fn clamp(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Add the pixel `(row, col)` to the last span, or start a new span. The pixels arrive sorted.
fn add_pixel(mut spans: Vec<Span>, (row, col): (u32, u32)) -> Vec<Span> {
    match spans.last_mut() {
        Some(span) if span.row == row && span.x_end == col => span.x_end += 1,
        _ => spans.push(Span {
            row,
            x_start: col,
            x_end: col + 1,
        }),
    }
    spans
}

/// The mask of an object.
#[derive(Debug, Clone, PartialEq)]
pub enum Mask {
    /// Zero or more polygons.
    Polygons(Vec<Polygon>),
    /// A bitmap in run-length encoding.
    Bitmap(Rle),
}

/// One object that the model found.
///
/// The `id` is not unique. Two objects can have the same `id`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Object {
    /// Number that the model gave to the object.
    pub id: Option<i64>,
    /// Name of the object.
    pub name: Option<String>,
    /// Bounding box.
    pub bbox: Option<Rect>,
    /// Point on the object.
    pub point: Option<Point>,
    /// Confidence from 0 to 1.
    pub score: Option<f32>,
    /// Mask of the object.
    pub mask: Option<Mask>,
    /// Place in the scene, for example `background left`.
    pub position: Option<String>,
    /// Number of identical things that the object stands for.
    pub count: Option<i64>,
    /// Attributes of the object, for example `color` and `red`.
    pub description: BTreeMap<String, String>,
}

/// One line of text that the model read in the image.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TextLine {
    /// The text.
    pub string: String,
    /// Bounding box of the text.
    pub bbox: Option<Rect>,
    /// Confidence from 0 to 1.
    pub score: Option<f32>,
}

/// A link between two objects. The fields hold object ids.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Relation {
    /// Id of the subject.
    pub subject: i64,
    /// Name of the link, for example `attached_to`.
    pub predicate: String,
    /// Id of the object.
    pub object: i64,
}

/// The value of one answer of a form.
#[derive(Debug, Clone, PartialEq)]
pub enum AnswerValue {
    /// A choice or a free word.
    Label(String),
    /// A whole number.
    Count(i64),
    /// A box in 0-1000 scale.
    Box(Rect),
}

/// One answer of a form.
#[derive(Debug, Clone, PartialEq)]
pub struct FormAnswer {
    /// The answer.
    pub value: AnswerValue,
    /// Probability of the answer, when the model gives one number.
    pub probability: Option<f32>,
    /// Probability of each choice, when the model gives a table.
    pub probabilities: BTreeMap<String, f32>,
}

/// The full output of one Mirage run. Every part can be empty.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    /// Description of the scene as text to text.
    pub scene: BTreeMap<String, String>,
    /// Objects found.
    pub objects: Vec<Object>,
    /// Regions. The shape is unknown, so each item stays raw.
    pub regions: Vec<Value>,
    /// Text lines.
    pub text: Vec<TextLine>,
    /// Relations between objects.
    pub relations: Vec<Relation>,
    /// Events. The shape is unknown, so each item stays raw.
    pub events: Vec<Value>,
    /// Reasoning of the model.
    pub reasoning: Option<String>,
    /// Form answers by field name.
    pub form: BTreeMap<String, FormAnswer>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rle(height: u32, width: u32, counts: &[u32]) -> Rle {
        Rle {
            height,
            width,
            counts: counts.to_vec(),
        }
    }

    fn span(row: u32, x_start: u32, x_end: u32) -> Span {
        Span {
            row,
            x_start,
            x_end,
        }
    }

    #[test]
    fn validate_accepts_matching_sum() {
        assert!(rle(4, 3, &[1, 2, 9]).validate().is_ok());
    }

    #[test]
    fn validate_rejects_wrong_sum() {
        let error = rle(4, 3, &[1, 2, 8]).validate();
        assert!(matches!(
            error,
            Err(ParseError::BadRle {
                expected: 12,
                actual: 11
            })
        ));
    }

    #[test]
    fn spans_merge_neighbour_columns_into_row_runs() {
        let spans = rle(4, 3, &[1, 2, 2, 2, 3, 1, 1]).spans();
        assert_eq!(spans, vec![span(1, 0, 2), span(2, 0, 3)]);
    }

    #[test]
    fn spans_split_a_run_that_crosses_a_column() {
        let spans = rle(4, 3, &[3, 3, 6]).spans();
        assert_eq!(spans, vec![span(0, 1, 2), span(1, 1, 2), span(3, 0, 1)]);
    }

    #[test]
    fn spans_keep_a_gap_in_a_row_as_two_runs() {
        // Columns 0 and 2 have row 0 set. Column 1 is empty.
        let spans = rle(2, 3, &[0, 1, 3, 1, 1]).spans();
        assert_eq!(spans, vec![span(0, 0, 1), span(0, 2, 3)]);
    }

    #[test]
    fn spans_of_an_empty_mask_are_empty() {
        let spans: Vec<Span> = Vec::new();
        assert_eq!(rle(4, 3, &[12]).spans(), spans);
    }

    #[test]
    fn spans_ignore_runs_after_the_last_pixel() {
        // The runs add up to 6, but the bitmap has only 2 pixels.
        assert_eq!(rle(1, 2, &[0, 6]).spans(), vec![span(0, 0, 2)]);
    }

    #[test]
    fn spans_at_the_last_column_do_not_overflow() {
        let spans = rle(1, u32::MAX, &[u32::MAX - 1, 3]).spans();
        assert_eq!(spans, vec![span(0, u32::MAX - 1, u32::MAX)]);
    }

    #[test]
    fn spans_of_zero_height_do_not_panic() {
        let spans: Vec<Span> = Vec::new();
        assert_eq!(rle(0, 3, &[0, 5]).spans(), spans);
    }
}
