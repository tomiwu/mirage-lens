//! The builders must reproduce the options and the forms of the real Mirage fixture.
#![allow(clippy::expect_used)]

use lens_core::task::{Field, Form, MaskFormat, Section, TaskError, TaskOptions};
use serde_json::Value;

const FIXTURE: &str = include_str!("data/mirage_raw_outputs.json");

fn fixture() -> Value {
    serde_json::from_str(FIXTURE).expect("fixture is valid JSON")
}

fn run<'a>(fixture: &'a Value, key: &str, part: &str) -> &'a Value {
    fixture
        .get(key)
        .and_then(|run| run.get(part))
        .expect("fixture run has the part")
}

fn options_for(key: &str) -> Result<TaskOptions, TaskError> {
    use Field::{Bbox, Count, Description, Mask, Point, Position, Score};
    use Section::{Events, Objects, Reasoning, Relations, Scene, Text};
    let options = TaskOptions::new();
    Ok(match key {
        "02_objects_bbox_score" => options.with_sections([Objects]).with_fields([Bbox, Score]),
        "03_masks_polygons" => options
            .with_sections([Objects])
            .with_fields([Bbox, Mask])
            .with_mask_format(MaskFormat::Polygons),
        "04_masks_largest" => options.with_sections([Objects]).with_fields([Mask]),
        "05_masks_bitmap" => options
            .with_sections([Objects])
            .with_fields([Mask])
            .with_mask_format(MaskFormat::Bitmap),
        "06_points_position_count" => {
            options
                .with_sections([Objects])
                .with_fields([Point, Position, Count, Description])
        }
        "07_text_ocr" => options.with_sections([Text]),
        "08_scene" => options.with_sections([Scene]),
        "09_relations_events" => options
            .with_sections([Objects, Relations, Events])
            .with_fields([Bbox]),
        "10_reasoning" => options.with_sections([Reasoning]),
        "11_language_pl" => options
            .with_sections([Scene, Objects])
            .with_fields([Bbox])
            .with_language("pl")?,
        _ => options,
    })
}

fn form_for(key: &str) -> Result<Form, TaskError> {
    let sign = Form::new().choice("sign", ["stop", "yield"]);
    match key {
        "f1_choice" => Ok(Form::new().choice("sign", ["stop", "yield", "speed limit"])),
        _ => sign
            .bbox("where", "sign")?
            .count("cars", 0, 5)
            .map(|form| form.text("words", 20)),
    }
}

#[test]
fn builder_reproduces_all_option_sets_of_the_fixture() -> Result<(), TaskError> {
    let fixture = fixture();
    let keys: Vec<&str> = fixture
        .as_object()
        .expect("fixture is an object")
        .iter()
        .filter(|(_, run)| run.get("options").is_some())
        .map(|(key, _)| key.as_str())
        .collect();
    assert_eq!(keys.len(), 11);
    for key in keys {
        let json: Value = serde_json::from_str(&options_for(key)?.to_json()).expect("valid JSON");
        assert_eq!(&json, run(&fixture, key, "options"), "{key}");
    }
    Ok(())
}

#[test]
fn builder_reproduces_both_forms_of_the_fixture() -> Result<(), TaskError> {
    let fixture = fixture();
    for key in ["f1_choice", "f2_count_box_text"] {
        let json: Value = serde_json::from_str(&form_for(key)?.to_json()).expect("valid JSON");
        assert_eq!(&json, run(&fixture, key, "form"), "{key}");
    }
    Ok(())
}
