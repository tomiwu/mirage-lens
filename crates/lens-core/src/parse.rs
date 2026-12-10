//! Parser for the raw JSON that Mirage returns.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::output::{
    AnswerValue, FormAnswer, Mask, Object, Output, Point, Polygon, Rect, Relation, Rle, TextLine,
};

/// The raw JSON of Mirage cannot become a typed output.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    /// The text is not JSON, or a value has the wrong type.
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A flat polygon list has an odd number of values.
    #[error("polygon has an odd number of values: {0}")]
    OddPolygonLength(usize),
    /// A box does not have four numbers.
    #[error("box needs 4 numbers, got {0}")]
    BadRect(usize),
    /// The runs of a bitmap mask do not add up to `height * width`.
    #[error("bitmap runs add up to {actual}, expected {expected}")]
    BadRle {
        /// The value `height * width`.
        expected: u64,
        /// The sum of the runs.
        actual: u64,
    },
    /// The value of a form answer is not a word, a whole number or a box.
    #[error("form answer `{0}` has a value of the wrong kind")]
    BadAnswer(String),
}

/// Parse the raw JSON of one Mirage run.
///
/// Unknown keys are ignored. Every part of the output is optional.
pub fn parse_output(json: &str) -> Result<Output, ParseError> {
    let raw: RawOutput = serde_json::from_str(json)?;
    Output::try_from(raw)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawOutput {
    scene: BTreeMap<String, String>,
    objects: Vec<RawObject>,
    regions: Vec<Value>,
    text: Vec<RawText>,
    relations: Vec<Relation>,
    events: Vec<Value>,
    reasoning: Option<String>,
    form: BTreeMap<String, RawAnswer>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawObject {
    id: Option<i64>,
    name: Option<String>,
    bbox: Option<Vec<f32>>,
    point: Option<[f32; 2]>,
    score: Option<f32>,
    mask: Option<RawMask>,
    position: Option<String>,
    count: Option<i64>,
    description: BTreeMap<String, String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawText {
    string: String,
    bbox: Option<Vec<f32>>,
    score: Option<f32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawMask {
    Flat(Vec<f32>),
    Many(Vec<Vec<f32>>),
    Bitmap(RawRle),
}

#[derive(Deserialize)]
struct RawRle {
    size: [u32; 2],
    counts: Vec<u32>,
}

#[derive(Deserialize)]
struct RawAnswer {
    value: Value,
    #[serde(default)]
    probability: Option<f32>,
    #[serde(default)]
    probabilities: BTreeMap<String, f32>,
}

impl TryFrom<RawOutput> for Output {
    type Error = ParseError;

    fn try_from(raw: RawOutput) -> Result<Self, ParseError> {
        Ok(Self {
            scene: raw.scene,
            objects: convert_all(raw.objects)?,
            regions: raw.regions,
            text: convert_all(raw.text)?,
            relations: raw.relations,
            events: raw.events,
            reasoning: raw.reasoning,
            form: convert_form(raw.form)?,
        })
    }
}

fn convert_all<R, T: TryFrom<R, Error = ParseError>>(items: Vec<R>) -> Result<Vec<T>, ParseError> {
    items.into_iter().map(T::try_from).collect()
}

fn convert_form(
    raw: BTreeMap<String, RawAnswer>,
) -> Result<BTreeMap<String, FormAnswer>, ParseError> {
    raw.into_iter()
        .map(|(name, answer)| form_answer(&name, answer).map(|done| (name, done)))
        .collect()
}

fn form_answer(name: &str, raw: RawAnswer) -> Result<FormAnswer, ParseError> {
    let value = answer_value(&raw.value).ok_or_else(|| ParseError::BadAnswer(name.to_owned()))?;
    Ok(FormAnswer {
        value,
        probability: raw.probability,
        probabilities: raw.probabilities,
    })
}

fn answer_value(value: &Value) -> Option<AnswerValue> {
    match value {
        Value::String(text) => Some(AnswerValue::Label(text.clone())),
        Value::Array(_) => box_value(value),
        other => other.as_i64().map(AnswerValue::Count),
    }
}

fn box_value(value: &Value) -> Option<AnswerValue> {
    let numbers: Vec<f32> = serde_json::from_value(value.clone()).ok()?;
    Rect::try_from(numbers).ok().map(AnswerValue::Box)
}

impl TryFrom<RawObject> for Object {
    type Error = ParseError;

    fn try_from(raw: RawObject) -> Result<Self, ParseError> {
        Ok(Self {
            id: raw.id,
            name: raw.name,
            bbox: raw.bbox.map(Rect::try_from).transpose()?,
            point: raw.point.map(|[x, y]| Point { x, y }),
            score: raw.score,
            mask: raw.mask.map(Mask::try_from).transpose()?,
            position: raw.position,
            count: raw.count,
            description: raw.description,
        })
    }
}

impl TryFrom<RawText> for TextLine {
    type Error = ParseError;

    fn try_from(raw: RawText) -> Result<Self, ParseError> {
        Ok(Self {
            string: raw.string,
            bbox: raw.bbox.map(Rect::try_from).transpose()?,
            score: raw.score,
        })
    }
}

impl TryFrom<Vec<f32>> for Rect {
    type Error = ParseError;

    fn try_from(numbers: Vec<f32>) -> Result<Self, ParseError> {
        match numbers[..] {
            [x1, y1, x2, y2] => Ok(Self { x1, y1, x2, y2 }),
            _ => Err(ParseError::BadRect(numbers.len())),
        }
    }
}

impl TryFrom<RawMask> for Mask {
    type Error = ParseError;

    fn try_from(raw: RawMask) -> Result<Self, ParseError> {
        match raw {
            RawMask::Flat(numbers) => flat_polygons(numbers).map(Self::Polygons),
            RawMask::Many(lists) => convert_all(lists).map(Self::Polygons),
            RawMask::Bitmap(rle) => Rle::try_from(rle).map(Self::Bitmap),
        }
    }
}

/// A flat list is one polygon. An empty list is no polygon.
fn flat_polygons(numbers: Vec<f32>) -> Result<Vec<Polygon>, ParseError> {
    if numbers.is_empty() {
        return Ok(Vec::new());
    }
    Polygon::try_from(numbers).map(|polygon| vec![polygon])
}

impl TryFrom<Vec<f32>> for Polygon {
    type Error = ParseError;

    fn try_from(numbers: Vec<f32>) -> Result<Self, ParseError> {
        if !numbers.len().is_multiple_of(2) {
            return Err(ParseError::OddPolygonLength(numbers.len()));
        }
        let points = numbers
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[x, y]| Point { x, y })
            .collect();
        Ok(Self(points))
    }
}

impl TryFrom<RawRle> for Rle {
    type Error = ParseError;

    fn try_from(raw: RawRle) -> Result<Self, ParseError> {
        let [height, width] = raw.size;
        let rle = Self {
            height,
            width,
            counts: raw.counts,
        };
        rle.validate()?;
        Ok(rle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object_with(field: &str) -> String {
        format!(r#"{{"objects":[{{"id":1,{field}}}]}}"#)
    }

    fn first_mask(json: &str) -> Option<Mask> {
        parse_output(json).ok()?.objects.into_iter().next()?.mask
    }

    #[test]
    fn empty_object_is_an_empty_output() {
        assert_eq!(parse_output("{}").ok(), Some(Output::default()));
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let output = parse_output(r#"{"extra":1,"objects":[{"id":2,"extra":[]}]}"#);
        assert_eq!(output.ok().map(|o| o.objects.len()), Some(1));
    }

    #[test]
    fn bad_json_is_a_json_error() {
        assert!(matches!(parse_output("{"), Err(ParseError::Json(_))));
        assert!(matches!(parse_output("3"), Err(ParseError::Json(_))));
    }

    #[test]
    fn odd_polygon_is_an_error() {
        let json = object_with(r#""mask":[1,2,3]"#);
        assert!(matches!(
            parse_output(&json),
            Err(ParseError::OddPolygonLength(3))
        ));
    }

    #[test]
    fn odd_polygon_in_a_list_is_an_error() {
        let json = object_with(r#""mask":[[1,2,3,4],[1]]"#);
        assert!(matches!(
            parse_output(&json),
            Err(ParseError::OddPolygonLength(1))
        ));
    }

    #[test]
    fn empty_mask_list_is_empty_polygons() {
        let json = object_with(r#""mask":[]"#);
        assert_eq!(first_mask(&json), Some(Mask::Polygons(Vec::new())));
    }

    #[test]
    fn flat_mask_is_one_polygon() {
        let json = object_with(r#""mask":[1,2,3,4]"#);
        let polygon = Polygon(vec![Point { x: 1.0, y: 2.0 }, Point { x: 3.0, y: 4.0 }]);
        assert_eq!(first_mask(&json), Some(Mask::Polygons(vec![polygon])));
    }

    #[test]
    fn bbox_with_three_numbers_is_an_error() {
        let json = object_with(r#""bbox":[1,2,3]"#);
        assert!(matches!(parse_output(&json), Err(ParseError::BadRect(3))));
    }

    #[test]
    fn text_bbox_with_five_numbers_is_an_error() {
        let json = r#"{"text":[{"string":"a","bbox":[1,2,3,4,5]}]}"#;
        assert!(matches!(parse_output(json), Err(ParseError::BadRect(5))));
    }

    #[test]
    fn point_and_missing_fields_parse() {
        let json = object_with(r#""point":[5,6]"#);
        let output = parse_output(&json).unwrap_or_default();
        let object = output.objects.first().cloned().unwrap_or_default();
        assert_eq!(object.point, Some(Point { x: 5.0, y: 6.0 }));
        assert_eq!(object.bbox, None);
        assert_eq!(object.mask, None);
        assert_eq!(object.count, None);
    }

    #[test]
    fn wrong_rle_sum_is_an_error() {
        let json = object_with(r#""mask":{"size":[2,2],"counts":[1,2]}"#);
        assert!(matches!(
            parse_output(&json),
            Err(ParseError::BadRle {
                expected: 4,
                actual: 3
            })
        ));
    }

    #[test]
    fn bitmap_mask_is_a_validated_rle() {
        let json = object_with(r#""mask":{"size":[2,2],"counts":[1,2,1]}"#);
        let rle = Rle {
            height: 2,
            width: 2,
            counts: vec![1, 2, 1],
        };
        assert_eq!(first_mask(&json), Some(Mask::Bitmap(rle)));
    }

    #[test]
    fn form_answers_parse_by_kind() {
        let json = r#"{"form":{
            "a":{"value":"x","probability":0.5},
            "b":{"value":3,"probabilities":{"3":1.0}},
            "c":{"value":[1,2,3,4]}}}"#;
        let form = parse_output(json).map(|o| o.form).unwrap_or_default();
        assert_eq!(
            form.get("a").map(|f| (&f.value, f.probability)),
            Some((&AnswerValue::Label("x".to_owned()), Some(0.5)))
        );
        assert_eq!(
            form.get("b").map(|f| (&f.value, f.probabilities.len())),
            Some((&AnswerValue::Count(3), 1))
        );
        let rect = Rect {
            x1: 1.0,
            y1: 2.0,
            x2: 3.0,
            y2: 4.0,
        };
        assert_eq!(
            form.get("c").map(|f| &f.value),
            Some(&AnswerValue::Box(rect))
        );
    }

    #[test]
    fn bad_form_values_are_errors() {
        let values = ["1.5", "null", "true", "[1,2]", r#"["a","b","c","d"]"#, "{}"];
        for value in values {
            let json = format!(r#"{{"form":{{"f":{{"value":{value}}}}}}}"#);
            assert!(
                matches!(parse_output(&json), Err(ParseError::BadAnswer(ref name)) if name == "f"),
                "value {value}"
            );
        }
    }

    #[test]
    fn form_answer_without_value_is_a_json_error() {
        let json = r#"{"form":{"f":{"probability":0.5}}}"#;
        assert!(matches!(parse_output(json), Err(ParseError::Json(_))));
    }

    #[test]
    fn errors_have_readable_messages() {
        let message = ParseError::BadRect(3).to_string();
        assert_eq!(message, "box needs 4 numbers, got 3");
    }
}
