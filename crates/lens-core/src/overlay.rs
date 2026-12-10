//! Overlay model: turns a parsed [`Output`] into drawing items in view coordinates.
//!
//! This module is pure. It has no dependency on egui. The painter only draws the items.

use std::collections::BTreeSet;

use crate::output::{AnswerValue, FormAnswer, Mask, Object, Output, Point, Rect, Relation, Span};

/// Size of the model scale. The model uses 0 to 1000 on both axes.
const SCALE: f32 = 1000.0;

/// A point in view pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewPoint {
    /// Horizontal position.
    pub x: f32,
    /// Vertical position.
    pub y: f32,
}

/// A rectangle in view pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewRect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl ViewRect {
    /// Make a rectangle from two opposite corners.
    pub fn from_corners(a: ViewPoint, b: ViewPoint) -> Self {
        Self {
            x: a.x,
            y: a.y,
            w: b.x - a.x,
            h: b.y - a.y,
        }
    }

    /// Return the centre of the rectangle.
    pub fn centre(&self) -> ViewPoint {
        ViewPoint {
            x: self.x + self.w / 2.0,
            y: self.y + self.h / 2.0,
        }
    }
}

/// Convert a count to `f32`. Image sizes and times are small, so the loss is not a problem.
#[allow(clippy::cast_precision_loss)]
fn as_f32(value: u64) -> f32 {
    value as f32
}

/// Return the largest rectangle with the frame aspect ratio, centred in `avail`.
///
/// A frame with a zero side gives `avail`.
pub fn fit_rect(frame_w: f32, frame_h: f32, avail: ViewRect) -> ViewRect {
    if frame_w <= 0.0 || frame_h <= 0.0 {
        return avail;
    }
    let scale = (avail.w / frame_w).min(avail.h / frame_h);
    let (w, h) = (frame_w * scale, frame_h * scale);
    ViewRect {
        x: avail.x + (avail.w - w) / 2.0,
        y: avail.y + (avail.h - h) / 2.0,
        w,
        h,
    }
}

/// Maps the 0-1000 scale of the model to view pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    view: ViewRect,
}

impl Mapping {
    /// Make a mapping for the video area `view`.
    pub fn new(view: ViewRect) -> Self {
        Self { view }
    }

    /// Map a position given as fractions (0 to 1) of the width and the height.
    pub fn fraction(&self, fx: f32, fy: f32) -> ViewPoint {
        ViewPoint {
            x: self.view.x + fx * self.view.w,
            y: self.view.y + fy * self.view.h,
        }
    }

    /// Map a point of the 0-1000 scale.
    pub fn point(&self, p: Point) -> ViewPoint {
        self.fraction(p.x / SCALE, p.y / SCALE)
    }

    /// Map a box of the 0-1000 scale.
    pub fn rect(&self, r: Rect) -> ViewRect {
        let top_left = self.point(Point { x: r.x1, y: r.y1 });
        let bottom_right = self.point(Point { x: r.x2, y: r.y2 });
        ViewRect::from_corners(top_left, bottom_right)
    }

    /// Map one run of a bitmap with the size `width` x `height` pixels.
    pub fn span(&self, span: Span, width: u32, height: u32) -> ViewRect {
        let (w, h) = (as_f32(u64::from(width)), as_f32(u64::from(height)));
        let column = |c: u32| as_f32(u64::from(c)) / w;
        let row = |r: u32| as_f32(u64::from(r)) / h;
        let top_left = self.fraction(column(span.x_start), row(span.row));
        let bottom_right = self.fraction(column(span.x_end), row(span.row + 1));
        ViewRect::from_corners(top_left, bottom_right)
    }
}

/// Choice of the elements to draw, and the fade of an old result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct DrawOptions {
    /// Draw boxes.
    pub boxes: bool,
    /// Draw masks (polygons and bitmaps).
    pub masks: bool,
    /// Draw points.
    pub points: bool,
    /// Draw the text lines (OCR).
    pub text: bool,
    /// Draw relations as lines.
    pub relations: bool,
    /// Show the reasoning as a note.
    pub reasoning: bool,
    /// Show the scene attributes as notes.
    pub scene: bool,
    /// Show the form answers as notes.
    pub form: bool,
    /// Age in milliseconds up to which the overlay is fully visible.
    pub fade_after_ms: u64,
    /// Time in milliseconds in which the overlay fades from full to nothing.
    pub fade_over_ms: u64,
}

impl Default for DrawOptions {
    fn default() -> Self {
        Self {
            boxes: true,
            masks: true,
            points: true,
            text: true,
            relations: true,
            reasoning: true,
            scene: true,
            form: true,
            fade_after_ms: 1000,
            fade_over_ms: 1000,
        }
    }
}

/// Return the opacity (1.0 to 0.0) of a result of the age `age_ms`.
///
/// The value is 1.0 up to `fade_after_ms`. Then it falls in a straight line to 0.0 over
/// `fade_over_ms`. A zero `fade_over_ms` is a hard cut.
pub fn alpha_for_age(age_ms: u64, options: &DrawOptions) -> f32 {
    let late = age_ms.saturating_sub(options.fade_after_ms);
    let over = options.fade_over_ms;
    if late == 0 {
        1.0
    } else if late >= over {
        0.0
    } else {
        1.0 - as_f32(late) / as_f32(over)
    }
}

/// A colour in 8-bit red, green and blue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The fixed colours for names.
const PALETTE: [Rgb; 10] = [
    Rgb(230, 25, 75),
    Rgb(60, 180, 75),
    Rgb(255, 225, 25),
    Rgb(0, 130, 200),
    Rgb(245, 130, 48),
    Rgb(145, 30, 180),
    Rgb(70, 240, 240),
    Rgb(240, 50, 230),
    Rgb(210, 245, 60),
    Rgb(250, 190, 212),
];

/// Hash a text with FNV-1a (32 bit). The value is the same on every platform and version.
fn fnv1a(text: &str) -> u32 {
    text.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// Return a stable colour for a name.
pub fn colour_for(name: &str) -> Rgb {
    let index = usize::try_from(fnv1a(name)).unwrap_or(0) % PALETTE.len();
    PALETTE.get(index).copied().unwrap_or(PALETTE[0])
}

/// One drawing item in view coordinates.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// A box with a label `name score`.
    Box {
        /// Place of the box.
        rect: ViewRect,
        /// Label of the box.
        label: String,
        /// Colour of the box.
        colour: Rgb,
    },
    /// A closed polygon mask.
    Polygon {
        /// Corners of the polygon.
        points: Vec<ViewPoint>,
        /// Colour of the polygon.
        colour: Rgb,
    },
    /// A bitmap mask. Each span is one thin rectangle for one run of one row.
    MaskSpans {
        /// The runs.
        spans: Vec<ViewRect>,
        /// Colour of the mask.
        colour: Rgb,
    },
    /// A point with a label.
    Point {
        /// Place of the point.
        pos: ViewPoint,
        /// Label of the point.
        label: String,
        /// Colour of the point.
        colour: Rgb,
    },
    /// A line of text that the model read (OCR).
    Text {
        /// Place of the text.
        rect: ViewRect,
        /// The text.
        string: String,
        /// Confidence from 0 to 1.
        score: Option<f32>,
    },
    /// A relation: a line from the subject box to the object box.
    Line {
        /// Centre of the subject box.
        from: ViewPoint,
        /// Centre of the object box.
        to: ViewPoint,
        /// Name of the relation.
        label: String,
    },
}

/// Everything to draw for one result.
#[derive(Debug, Clone, PartialEq)]
pub struct Overlay {
    /// Opacity from 0.0 to 1.0.
    pub alpha: f32,
    /// Drawing items. Masks come first, so that boxes and text lie on top.
    pub items: Vec<Item>,
    /// Lines of text for the notes panel.
    pub notes: Vec<String>,
}

/// Build the overlay of `output` for the video area `view`.
///
/// `age_ms` is the age of the result. It sets the opacity.
pub fn build_overlay(
    output: &Output,
    view: &ViewRect,
    options: &DrawOptions,
    age_ms: u64,
) -> Overlay {
    let map = Mapping::new(*view);
    let objects = &output.objects;
    let items = [
        gated(options.masks, || mask_items(&map, objects)),
        gated(options.boxes, || box_items(&map, objects)),
        gated(options.points, || point_items(&map, objects)),
        gated(options.text, || text_items(&map, output)),
        gated(options.relations, || line_items(&map, output)),
    ];
    let notes = [
        gated(options.scene, || scene_notes(output)),
        gated(options.reasoning, || reasoning_notes(output)),
        gated(options.form, || form_notes(output)),
        gated(options.relations, || duplicate_notes(output)),
    ];
    Overlay {
        alpha: alpha_for_age(age_ms, options),
        items: items.concat(),
        notes: notes.concat(),
    }
}

/// Run `build` only when `enabled` is true. Otherwise return an empty list.
fn gated<T>(enabled: bool, build: impl FnOnce() -> Vec<T>) -> Vec<T> {
    enabled.then(build).unwrap_or_default()
}

/// Return the label `name score` of an object. A missing part is left out.
fn label_of(object: &Object) -> String {
    let score = object.score.map(|s| format!("{s:.2}"));
    [object.name.clone(), score]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Return the colour of an object. It depends on the name.
fn colour_of(object: &Object) -> Rgb {
    colour_for(object.name.as_deref().unwrap_or_default())
}

fn box_items(map: &Mapping, objects: &[Object]) -> Vec<Item> {
    let item = |o: &Object| {
        Some(Item::Box {
            rect: map.rect(o.bbox?),
            label: label_of(o),
            colour: colour_of(o),
        })
    };
    objects.iter().filter_map(item).collect()
}

fn point_items(map: &Mapping, objects: &[Object]) -> Vec<Item> {
    let item = |o: &Object| {
        Some(Item::Point {
            pos: map.point(o.point?),
            label: label_of(o),
            colour: colour_of(o),
        })
    };
    objects.iter().filter_map(item).collect()
}

fn mask_items(map: &Mapping, objects: &[Object]) -> Vec<Item> {
    let item = |o: &Object| Some(mask_to_items(map, o.mask.as_ref()?, colour_of(o)));
    objects.iter().filter_map(item).flatten().collect()
}

/// Make the items of one mask: one for each polygon, or one for a whole bitmap.
fn mask_to_items(map: &Mapping, mask: &Mask, colour: Rgb) -> Vec<Item> {
    match mask {
        Mask::Polygons(polygons) => polygons
            .iter()
            .map(|polygon| Item::Polygon {
                points: polygon.0.iter().map(|&p| map.point(p)).collect(),
                colour,
            })
            .collect(),
        Mask::Bitmap(rle) => {
            let spans = rle.spans();
            let rects = spans.iter().map(|&s| map.span(s, rle.width, rle.height));
            vec![Item::MaskSpans {
                spans: rects.collect(),
                colour,
            }]
        }
    }
}

fn text_items(map: &Mapping, output: &Output) -> Vec<Item> {
    let item = |t: &crate::output::TextLine| {
        Some(Item::Text {
            rect: map.rect(t.bbox?),
            string: t.string.clone(),
            score: t.score,
        })
    };
    output.text.iter().filter_map(item).collect()
}

/// Return the first object with the id `id`.
fn first_with_id(objects: &[Object], id: i64) -> Option<&Object> {
    objects.iter().find(|o| o.id == Some(id))
}

/// Return the centre of the box of the first object with the id `id`.
fn centre_of(map: &Mapping, objects: &[Object], id: i64) -> Option<ViewPoint> {
    let rect = first_with_id(objects, id)?.bbox?;
    Some(map.rect(rect).centre())
}

fn line_items(map: &Mapping, output: &Output) -> Vec<Item> {
    let item = |r: &Relation| {
        Some(Item::Line {
            from: centre_of(map, &output.objects, r.subject)?,
            to: centre_of(map, &output.objects, r.object)?,
            label: r.predicate.clone(),
        })
    };
    output.relations.iter().filter_map(item).collect()
}

fn scene_notes(output: &Output) -> Vec<String> {
    let note = |(key, value): (&String, &String)| format!("{key}: {value}");
    output.scene.iter().map(note).collect()
}

fn reasoning_notes(output: &Output) -> Vec<String> {
    output.reasoning.iter().cloned().collect()
}

fn form_notes(output: &Output) -> Vec<String> {
    let note = |(name, answer): (&String, &FormAnswer)| form_note(name, answer);
    output.form.iter().map(note).collect()
}

/// Write one answer as `name: value (p=0.91)`.
///
/// For a table of choices, the value is the best choice and `p` is its probability.
fn form_note(name: &str, answer: &FormAnswer) -> String {
    let best = answer
        .probabilities
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1));
    let (text, probability) = match best {
        Some((label, p)) => (label.clone(), Some(*p)),
        None => (value_text(&answer.value), answer.probability),
    };
    let suffix = probability.map(|p| format!(" (p={p:.2})"));
    format!("{name}: {text}{}", suffix.unwrap_or_default())
}

fn value_text(value: &AnswerValue) -> String {
    match value {
        AnswerValue::Label(label) => label.clone(),
        AnswerValue::Count(count) => count.to_string(),
        AnswerValue::Box(r) => format!("box {:.0} {:.0} {:.0} {:.0}", r.x1, r.y1, r.x2, r.y2),
    }
}

/// Return a note for each id that a relation uses and that two objects have.
fn duplicate_notes(output: &Output) -> Vec<String> {
    let count = |id: i64| output.objects.iter().filter(|o| o.id == Some(id)).count();
    let ids: BTreeSet<i64> = output
        .relations
        .iter()
        .flat_map(|r| [r.subject, r.object])
        .filter(|&id| count(id) > 1)
        .collect();
    ids.into_iter()
        .map(|id| format!("duplicate id {id}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> ViewRect {
        ViewRect { x, y, w, h }
    }

    #[test]
    fn fit_rect_letterboxes_each_shape() {
        let avail = rect(10.0, 20.0, 800.0, 600.0);
        let cases = [
            // wider frame: bars above and below
            (1600.0, 600.0, rect(10.0, 170.0, 800.0, 300.0)),
            // taller frame: bars left and right
            (300.0, 600.0, rect(260.0, 20.0, 300.0, 600.0)),
            // same ratio: the whole area
            (400.0, 300.0, avail),
            // no frame: the whole area
            (0.0, 300.0, avail),
            (400.0, 0.0, avail),
        ];
        for (w, h, expected) in cases {
            assert_eq!(fit_rect(w, h, avail), expected, "frame {w}x{h}");
        }
    }

    #[test]
    fn mapping_scales_points_and_boxes_into_the_view() {
        let map = Mapping::new(rect(100.0, 50.0, 500.0, 250.0));
        let p = map.point(Point {
            x: 500.0,
            y: 1000.0,
        });
        assert_eq!(p, ViewPoint { x: 350.0, y: 300.0 });
        let r = map.rect(Rect {
            x1: 0.0,
            y1: 200.0,
            x2: 1000.0,
            y2: 600.0,
        });
        assert_eq!(r, rect(100.0, 100.0, 500.0, 100.0));
    }

    #[test]
    fn mapping_maps_a_bitmap_span_by_its_own_size() {
        let map = Mapping::new(rect(0.0, 0.0, 400.0, 200.0));
        let span = Span {
            row: 1,
            x_start: 2,
            x_end: 6,
        };
        assert_eq!(map.span(span, 8, 4), rect(100.0, 50.0, 200.0, 50.0));
    }

    #[test]
    fn alpha_for_age_falls_in_a_straight_line() {
        let options = DrawOptions::default();
        let cases = [(0, 1.0), (1000, 1.0), (1500, 0.5), (2000, 0.0), (5000, 0.0)];
        for (age, expected) in cases {
            assert!(
                (alpha_for_age(age, &options) - expected).abs() < 1e-6,
                "age {age}"
            );
        }
    }

    #[test]
    fn alpha_for_age_with_zero_fade_is_a_hard_cut() {
        let options = DrawOptions {
            fade_over_ms: 0,
            ..DrawOptions::default()
        };
        assert!((alpha_for_age(1000, &options) - 1.0).abs() < 1e-6);
        assert!(alpha_for_age(1001, &options).abs() < 1e-6);
    }

    #[test]
    fn fnv1a_matches_the_published_test_values() {
        assert_eq!(fnv1a(""), 0x811c_9dc5);
        assert_eq!(fnv1a("a"), 0xe40c_292c);
        assert_eq!(fnv1a("foobar"), 0xbf9c_f968);
    }

    #[test]
    fn colour_for_is_stable() {
        // The hash of "a" ends in 0 and so does the hash of "foobar". "tree" gives 3, "stop sign" 2.
        assert_eq!(colour_for("a"), PALETTE[0]);
        assert_eq!(colour_for("foobar"), PALETTE[0]);
        assert_eq!(colour_for("tree"), Rgb(0, 130, 200));
        assert_eq!(colour_for("stop sign"), Rgb(255, 225, 25));
    }

    #[test]
    fn empty_output_gives_an_empty_overlay() {
        let view = rect(0.0, 0.0, 100.0, 100.0);
        let overlay = build_overlay(&Output::default(), &view, &DrawOptions::default(), 0);
        assert_eq!(overlay.items.len(), 0);
        assert_eq!(overlay.notes.len(), 0);
        assert!((overlay.alpha - 1.0).abs() < 1e-6);
    }

    fn object(id: i64, bbox: Option<Rect>) -> Object {
        Object {
            id: Some(id),
            bbox,
            ..Object::default()
        }
    }

    fn relation_output(objects: Vec<Object>, subject: i64, object: i64) -> Output {
        Output {
            objects,
            relations: vec![Relation {
                subject,
                predicate: "on".to_string(),
                object,
            }],
            ..Output::default()
        }
    }

    fn lines_and_notes(output: &Output) -> (usize, Vec<String>) {
        let view = rect(0.0, 0.0, 1000.0, 1000.0);
        let overlay = build_overlay(output, &view, &DrawOptions::default(), 0);
        let is_line = |i: &&Item| matches!(i, Item::Line { .. });
        (overlay.items.iter().filter(is_line).count(), overlay.notes)
    }

    #[test]
    fn duplicate_id_uses_the_first_object_and_adds_a_note() {
        let first = Rect {
            x1: 0.0,
            y1: 0.0,
            x2: 100.0,
            y2: 100.0,
        };
        let other = Rect {
            x1: 500.0,
            y1: 500.0,
            x2: 600.0,
            y2: 600.0,
        };
        let output = relation_output(
            vec![
                object(1, Some(first)),
                object(1, Some(other)),
                object(2, Some(other)),
            ],
            1,
            2,
        );
        let view = rect(0.0, 0.0, 1000.0, 1000.0);
        let overlay = build_overlay(&output, &view, &DrawOptions::default(), 0);
        let from = overlay.items.iter().find_map(|i| match i {
            Item::Line { from, .. } => Some(*from),
            _ => None,
        });
        assert_eq!(from, Some(ViewPoint { x: 50.0, y: 50.0 }));
        assert_eq!(overlay.notes, vec!["duplicate id 1".to_string()]);
    }

    #[test]
    fn relation_with_a_missing_id_or_box_is_skipped() {
        let some = Some(Rect {
            x1: 0.0,
            y1: 0.0,
            x2: 10.0,
            y2: 10.0,
        });
        let cases = [
            relation_output(vec![object(1, some)], 1, 9),
            relation_output(vec![object(1, some)], 9, 1),
            relation_output(vec![object(1, some), object(2, None)], 1, 2),
            relation_output(vec![object(1, None), object(2, some)], 1, 2),
        ];
        for output in &cases {
            assert_eq!(lines_and_notes(output), (0, Vec::new()));
        }
    }

    #[test]
    fn objects_without_a_part_give_no_item_for_it() {
        let output = Output {
            objects: vec![Object::default()],
            ..Output::default()
        };
        let view = rect(0.0, 0.0, 100.0, 100.0);
        let overlay = build_overlay(&output, &view, &DrawOptions::default(), 0);
        assert_eq!(overlay.items.len(), 0);
    }

    #[test]
    fn label_leaves_out_a_missing_name_or_score() {
        let mut o = Object::default();
        assert_eq!(label_of(&o), "");
        o.score = Some(0.5);
        assert_eq!(label_of(&o), "0.50");
        o.name = Some("car".to_string());
        assert_eq!(label_of(&o), "car 0.50");
        o.score = None;
        assert_eq!(label_of(&o), "car");
    }

    #[test]
    fn form_notes_show_the_best_choice_or_the_plain_value() {
        let table = FormAnswer {
            value: AnswerValue::Label("stop".to_string()),
            probability: None,
            probabilities: [("stop".to_string(), 0.9), ("yield".to_string(), 0.1)].into(),
        };
        let plain = |value, probability| FormAnswer {
            value,
            probability,
            probabilities: BTreeMap::default(),
        };
        let box_value = AnswerValue::Box(Rect {
            x1: 1.0,
            y1: 2.0,
            x2: 3.0,
            y2: 4.0,
        });
        let cases = [
            (table, "a: stop (p=0.90)"),
            (plain(AnswerValue::Count(3), Some(0.5)), "a: 3 (p=0.50)"),
            (plain(AnswerValue::Label("x".to_string()), None), "a: x"),
            (plain(box_value, None), "a: box 1 2 3 4"),
        ];
        for (answer, expected) in cases {
            assert_eq!(form_note("a", &answer), expected);
        }
    }
}
