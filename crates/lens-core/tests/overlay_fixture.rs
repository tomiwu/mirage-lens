//! The overlay of the real Mirage results must fit the view.
#![allow(clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use lens_core::output::Output;
use lens_core::overlay::{DrawOptions, Item, Overlay, ViewRect, build_overlay};
use lens_core::parse::parse_output;
use serde_json::Value;

const FIXTURE: &str = include_str!("data/mirage_raw_outputs.json");
/// One pixel of the 512x342 bitmap, in view units (1000 / 342, rounded up).
const ONE_BITMAP_PIXEL: f32 = 3.0;
const VIEW: ViewRect = ViewRect {
    x: 0.0,
    y: 0.0,
    w: 1000.0,
    h: 1000.0,
};

fn parsed(name: &str) -> Output {
    let mut runs: BTreeMap<String, Value> = serde_json::from_str(FIXTURE).expect("valid fixture");
    let result = runs.remove(name).expect("run exists");
    parse_output(&result["result"].to_string()).expect("result parses")
}

fn overlay_with(name: &str, options: &DrawOptions) -> Overlay {
    build_overlay(&parsed(name), &VIEW, options, 0)
}

fn overlay_of(name: &str) -> Overlay {
    overlay_with(name, &DrawOptions::default())
}

fn pick_box(item: &Item) -> Option<(&ViewRect, &str)> {
    match item {
        Item::Box { rect, label, .. } => Some((rect, label.as_str())),
        _ => None,
    }
}

fn boxes(overlay: &Overlay) -> Vec<(&ViewRect, &str)> {
    overlay.items.iter().filter_map(pick_box).collect()
}

/// Check that `rect` lies in `outer`, give or take `eps` view units.
fn inside(rect: &ViewRect, outer: &ViewRect, eps: f32) -> bool {
    rect.x >= outer.x - eps
        && rect.y >= outer.y - eps
        && rect.x + rect.w <= outer.x + outer.w + eps
        && rect.y + rect.h <= outer.y + outer.h + eps
}

#[test]
fn default_run_has_seven_boxes_and_the_first_is_the_tree() {
    let overlay = overlay_of("01_default_full");
    let boxes = boxes(&overlay);
    assert_eq!(boxes.len(), 7);
    assert_eq!(boxes.first().map(|b| b.1), Some("tree 0.55"));
}

#[test]
fn default_run_has_the_ocr_text_and_one_relation_line() {
    let overlay = overlay_of("01_default_full");
    let texts = overlay
        .items
        .iter()
        .filter(|i| matches!(i, Item::Text { string, .. } if string == "ARRÉT"))
        .count();
    let lines = overlay
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { .. }))
        .count();
    assert_eq!((texts, lines), (1, 1));
}

#[test]
fn default_run_polygon_points_lie_inside_the_view() {
    let overlay = overlay_of("01_default_full");
    let mut count = 0;
    for item in &overlay.items {
        if let Item::Polygon { points, .. } = item {
            count += points.len();
            assert!(points.iter().all(|p| (0.0..=1000.0).contains(&p.x)));
            assert!(points.iter().all(|p| (0.0..=1000.0).contains(&p.y)));
        }
    }
    assert!(count > 0);
}

#[test]
fn default_run_notes_hold_scene_and_reasoning() {
    let overlay = overlay_of("01_default_full");
    assert!(overlay.notes.contains(&"sky: blue".to_string()));
    assert!(
        overlay
            .notes
            .iter()
            .any(|n| n.starts_with("lang: en | red octagonal"))
    );
}

#[test]
fn bitmap_spans_of_the_stop_sign_lie_inside_its_box() {
    let sign = boxes(&overlay_of("01_default_full"))
        .into_iter()
        .find(|b| b.1.starts_with("stop sign"))
        .map(|b| *b.0)
        .expect("stop sign box");
    let overlay = overlay_of("05_masks_bitmap");
    let spans: Vec<&Vec<ViewRect>> = overlay
        .items
        .iter()
        .filter_map(|i| match i {
            Item::MaskSpans { spans, .. } => Some(spans),
            _ => None,
        })
        .collect();
    assert_eq!(spans.len(), 7);
    let stop_sign = spans.get(4).expect("stop sign mask");
    assert_ne!(stop_sign.len(), 0);
    let worst = stop_sign
        .iter()
        .filter(|s| !inside(s, &sign, ONE_BITMAP_PIXEL))
        .collect::<Vec<_>>();
    assert!(worst.is_empty(), "box {sign:?} out {worst:?}");
}

#[test]
fn form_answers_become_notes() {
    let choice = overlay_of("f1_choice");
    assert_eq!(choice.notes, vec!["sign: stop (p=0.76)".to_string()]);
    let mixed = overlay_of("f2_count_box_text");
    assert!(mixed.notes.contains(&"cars: 0 (p=0.95)".to_string()));
    assert!(
        mixed
            .notes
            .contains(&"where: box 378 237 645 437 (p=0.21)".to_string())
    );
}

#[test]
fn each_flag_removes_its_kind() {
    type Flag = fn(&mut DrawOptions);
    type Count = fn(&Overlay) -> usize;
    let cases: [(&str, &str, Flag, Count); 8] = [
        (
            "01_default_full",
            "boxes",
            |o| o.boxes = false,
            |o| boxes(o).len(),
        ),
        (
            "01_default_full",
            "masks",
            |o| o.masks = false,
            |o| {
                o.items
                    .iter()
                    .filter(|i| matches!(i, Item::Polygon { .. }))
                    .count()
            },
        ),
        (
            "06_points_position_count",
            "points",
            |o| o.points = false,
            |o| {
                o.items
                    .iter()
                    .filter(|i| matches!(i, Item::Point { .. }))
                    .count()
            },
        ),
        (
            "01_default_full",
            "text",
            |o| o.text = false,
            |o| {
                o.items
                    .iter()
                    .filter(|i| matches!(i, Item::Text { .. }))
                    .count()
            },
        ),
        (
            "01_default_full",
            "relations",
            |o| o.relations = false,
            |o| {
                o.items
                    .iter()
                    .filter(|i| matches!(i, Item::Line { .. }))
                    .count()
            },
        ),
        (
            "01_default_full",
            "reasoning",
            |o| o.reasoning = false,
            |o| o.notes.iter().filter(|n| n.starts_with("lang: en")).count(),
        ),
        (
            "01_default_full",
            "scene",
            |o| o.scene = false,
            |o| o.notes.iter().filter(|n| n.starts_with("sky: ")).count(),
        ),
        ("f1_choice", "form", |o| o.form = false, |o| o.notes.len()),
    ];
    for (run, kind, disable, count) in cases {
        let mut options = DrawOptions::default();
        assert!(count(&overlay_with(run, &options)) > 0, "{kind} is present");
        disable(&mut options);
        assert_eq!(count(&overlay_with(run, &options)), 0, "{kind} is removed");
    }
}
