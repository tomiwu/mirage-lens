//! The parser must read every real Mirage result of the fixture.
#![allow(clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use lens_core::output::{AnswerValue, Mask, Output, Rect, Relation, Rle};
use lens_core::parse::parse_output;
use serde_json::Value;

const FIXTURE: &str = include_str!("data/mirage_raw_outputs.json");

fn results() -> BTreeMap<String, Value> {
    let runs: BTreeMap<String, Value> = serde_json::from_str(FIXTURE).expect("valid fixture");
    runs.into_iter()
        .map(|(name, run)| (name, run.get("result").expect("run has result").clone()))
        .collect()
}

fn parsed(name: &str) -> Output {
    let result = results().remove(name).expect("run exists");
    parse_output(&result.to_string()).expect("result parses")
}

fn rect(x1: f32, y1: f32, x2: f32, y2: f32) -> Rect {
    Rect { x1, y1, x2, y2 }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn all_thirteen_results_parse() {
    let all = results();
    assert_eq!(all.len(), 13);
    for (name, result) in all {
        assert!(parse_output(&result.to_string()).is_ok(), "run {name}");
    }
}

#[test]
fn default_run_has_the_stop_sign_object() {
    let output = parsed("01_default_full");
    let sign = output
        .objects
        .iter()
        .find(|o| o.name.as_deref() == Some("stop sign"))
        .expect("stop sign");
    assert_eq!(sign.id, Some(4));
    assert_eq!(sign.bbox, Some(rect(378.0, 237.0, 645.0, 437.0)));
    assert!(sign.score.is_some_and(|s| close(s, 0.644)));
    assert_eq!(sign.position.as_deref(), Some("center"));
    assert_eq!(
        sign.description.get("shape").map(String::as_str),
        Some("octagonal")
    );
    assert!(matches!(&sign.mask, Some(Mask::Polygons(p)) if p.len() == 1));
    assert_eq!(output.scene.get("sky").map(String::as_str), Some("blue"));
    assert_eq!(output.regions.len(), 0);
    assert_eq!(output.events.len(), 0);
}

#[test]
fn object_ids_are_not_unique() {
    let output = parsed("01_default_full");
    let trees = output.objects.iter().filter(|o| o.id == Some(1)).count();
    assert_eq!(trees, 2);
}

#[test]
fn polygon_run_gives_several_polygons() {
    let output = parsed("03_masks_polygons");
    let first = output.objects.first().expect("object");
    assert!(matches!(&first.mask, Some(Mask::Polygons(p)) if p.len() == 2));
}

#[test]
fn points_run_has_points_and_no_boxes() {
    let output = parsed("06_points_position_count");
    let sign = output.objects.get(4).expect("fifth object");
    assert_eq!(sign.point.map(|p| (p.x, p.y)), Some((511.0, 337.0)));
    assert_eq!(sign.bbox, None);
}

#[test]
fn ocr_run_has_the_text_line() {
    let output = parsed("07_text_ocr");
    let line = output.text.first().expect("text line");
    assert_eq!(line.string, "ARRÉT");
    assert_eq!(line.bbox, Some(rect(364.0, 296.0, 660.0, 379.0)));
    assert!(line.score.is_some_and(|s| close(s, 0.857)));
}

#[test]
fn relation_run_has_attached_to() {
    let output = parsed("09_relations_events");
    let relation = Relation {
        subject: 4,
        predicate: "attached_to".to_owned(),
        object: 2,
    };
    assert_eq!(output.relations, vec![relation]);
}

#[test]
fn reasoning_run_has_the_string() {
    let output = parsed("10_reasoning");
    let text = output.reasoning.expect("reasoning");
    assert!(text.starts_with("lang: en | red octagonal stop sign on black pole"));
    assert!(text.ends_with("cannot know the driver or the exact location"));
}

#[test]
fn polish_run_keeps_the_scene_text() {
    let output = parsed("11_language_pl");
    assert_eq!(
        output.scene.get("time_of_day").map(String::as_str),
        Some("dzień")
    );
    assert_eq!(
        output.scene.get("lighting").map(String::as_str),
        Some("światło dzienne")
    );
}

#[test]
fn choice_form_has_label_and_table() {
    let output = parsed("f1_choice");
    let sign = output.form.get("sign").expect("sign");
    assert_eq!(sign.value, AnswerValue::Label("stop".to_owned()));
    assert_eq!(sign.probability, None);
    assert_eq!(sign.probabilities.len(), 4);
}

#[test]
fn mixed_form_has_every_answer_kind() {
    let output = parsed("f2_count_box_text");
    let sign = output.form.get("sign").expect("sign");
    assert_eq!(sign.value, AnswerValue::Label("stop".to_owned()));
    assert!(
        sign.probabilities
            .get("stop")
            .is_some_and(|p| close(*p, 0.905_610_7))
    );
    let wher = output.form.get("where").expect("where");
    assert_eq!(
        wher.value,
        AnswerValue::Box(rect(378.0, 237.0, 645.0, 437.0))
    );
    assert!(wher.probability.is_some_and(|p| close(p, 0.210_237_47)));
    let cars = output.form.get("cars").expect("cars");
    assert_eq!(cars.value, AnswerValue::Count(0));
    assert_eq!(cars.probabilities.len(), 6);
    let words = output.form.get("words").expect("words");
    assert_eq!(words.value, AnswerValue::Label("-".to_owned()));
    assert!(words.probability.is_some_and(|p| close(p, 0.049_645_5)));
}

fn bitmap(mask: Option<&Mask>) -> &Rle {
    match mask {
        Some(Mask::Bitmap(rle)) => rle,
        other => panic!("expected a bitmap, got {other:?}"),
    }
}

#[test]
fn bitmap_masks_validate_and_match_their_boxes() {
    let output = parsed("05_masks_bitmap");
    assert_eq!(output.objects.len(), 7);
    for object in &output.objects {
        let rle = bitmap(object.mask.as_ref());
        assert!(rle.validate().is_ok());
        assert_eq!((rle.height, rle.width), (512, 342));
    }
}

#[test]
fn stop_sign_spans_lie_inside_its_box() {
    let output = parsed("05_masks_bitmap");
    let sign = output
        .objects
        .iter()
        .find(|o| o.name.as_deref() == Some("stop sign"))
        .expect("stop sign");
    let rle = bitmap(sign.mask.as_ref());
    let spans = rle.spans();
    assert_ne!(spans.len(), 0);
    let (w, h) = (f64::from(rle.width), f64::from(rle.height));
    // The box is 378,237,645,437 on the 0-1000 scale. Allow 2 pixels for rounding.
    let (left, right) = (378.0 / 1000.0 * w - 2.0, 645.0 / 1000.0 * w + 2.0);
    let (top, bottom) = (237.0 / 1000.0 * h - 2.0, 437.0 / 1000.0 * h + 2.0);
    for span in spans {
        assert!(
            f64::from(span.x_start) >= left && f64::from(span.x_end) <= right,
            "{span:?}"
        );
        assert!(
            f64::from(span.row) >= top && f64::from(span.row) <= bottom,
            "{span:?}"
        );
    }
}
