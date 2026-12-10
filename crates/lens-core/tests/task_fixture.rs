//! The builders must reproduce the options and the forms of the real Mirage fixture.
#![allow(clippy::expect_used)]

use lens_core::task::{Field, Form, MaskFormat, Section, TaskError, TaskOptions};
use serde_json::Value;

const FIXTURE: &str = include_str!("data/mirage_raw_outputs.json");

fn parse(json: &str) -> Value {
    serde_json::from_str(json).expect("valid JSON")
}

fn run<'a>(fixture: &'a Value, key: &str, part: &str) -> &'a Value {
    fixture
        .get(key)
        .and_then(|run| run.get(part))
        .expect("fixture run has the part")
}

/// The builder input for each fixture run that has an `options` object.
fn option_cases() -> Result<Vec<(&'static str, TaskOptions)>, TaskError> {
    use Field::{Bbox, Count, Description, Mask, Point, Position, Score};
    use Section::{Events, Objects, Reasoning, Relations, Scene, Text};
    let objects = || TaskOptions::new().with_sections([Objects]);
    Ok(vec![
        ("01_default_full", TaskOptions::new()),
        (
            "02_objects_bbox_score",
            objects().with_fields([Bbox, Score]),
        ),
        (
            "03_masks_polygons",
            objects()
                .with_fields([Bbox, Mask])
                .with_mask_format(MaskFormat::Polygons),
        ),
        ("04_masks_largest", objects().with_fields([Mask])),
        (
            "05_masks_bitmap",
            objects()
                .with_fields([Mask])
                .with_mask_format(MaskFormat::Bitmap),
        ),
        (
            "06_points_position_count",
            objects().with_fields([Point, Position, Count, Description]),
        ),
        ("07_text_ocr", TaskOptions::new().with_sections([Text])),
        ("08_scene", TaskOptions::new().with_sections([Scene])),
        (
            "09_relations_events",
            TaskOptions::new()
                .with_sections([Objects, Relations, Events])
                .with_fields([Bbox]),
        ),
        (
            "10_reasoning",
            TaskOptions::new().with_sections([Reasoning]),
        ),
        (
            "11_language_pl",
            TaskOptions::new()
                .with_sections([Scene, Objects])
                .with_fields([Bbox])
                .with_language("pl")?,
        ),
    ])
}

#[test]
fn builder_reproduces_all_option_sets_of_the_fixture() -> Result<(), TaskError> {
    let fixture = parse(FIXTURE);
    let runs_with_options = fixture
        .as_object()
        .expect("fixture is an object")
        .values()
        .filter(|run| run.get("options").is_some())
        .count();
    let cases = option_cases()?;
    assert_eq!(runs_with_options, 11);
    assert_eq!(cases.len(), runs_with_options);
    for (key, options) in cases {
        assert_eq!(
            &parse(&options.to_json()),
            run(&fixture, key, "options"),
            "{key}"
        );
    }
    Ok(())
}

#[test]
fn builder_reproduces_both_forms_of_the_fixture() -> Result<(), TaskError> {
    let fixture = parse(FIXTURE);
    let cases = [
        (
            "f1_choice",
            Form::new().choice("sign", ["stop", "yield", "speed limit"]),
        ),
        (
            "f2_count_box_text",
            Form::new()
                .choice("sign", ["stop", "yield"])
                .bbox("where", "sign")?
                .count("cars", 0, 5)?
                .text("words", 20),
        ),
    ];
    for (key, form) in cases {
        assert_eq!(&parse(&form.to_json()), run(&fixture, key, "form"), "{key}");
    }
    Ok(())
}
