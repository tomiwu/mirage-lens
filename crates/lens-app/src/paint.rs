//! Painter functions: draw the items of an `Overlay` with egui.
//!
//! Each function draws one kind of item. They hold no model code. Every colour alpha is
//! multiplied by the alpha of the overlay.

use egui::{
    Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use lens_core::overlay::{Item, Overlay, Rgb, ViewPoint, ViewRect};

/// Alpha of a mask fill: about 25%.
const MASK_FILL_ALPHA: u8 = 64;
/// Alpha of the dark block behind the notes.
const NOTES_BACK_ALPHA: u8 = 150;
/// Width of the stroke of a box.
const BOX_STROKE: f32 = 2.0;
/// Width of the stroke of a text box.
const TEXT_STROKE: f32 = 1.0;
/// Radius of a point.
const POINT_RADIUS: f32 = 4.0;
/// Space between the notes and the border of the video.
const NOTES_MARGIN: f32 = 8.0;
/// Colour of the OCR text and its box.
const TEXT_COLOUR: Rgb = Rgb(255, 255, 255);
/// Colour of the notes text.
const NOTES_COLOUR: Rgb = Rgb(255, 255, 255);
/// Colour of the block behind the notes.
const NOTES_BACK: Rgb = Rgb(0, 0, 0);

fn font() -> FontId {
    FontId::proportional(12.0)
}

/// Convert a float from 0 to 255 to a byte. Out of range values are cut.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_byte(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

/// Make a colour with the base alpha `base` times the overlay alpha.
fn tint(colour: Rgb, base: u8, alpha: f32) -> Color32 {
    let Rgb(r, g, b) = colour;
    let a = to_byte(f32::from(base) * alpha.clamp(0.0, 1.0));
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn pos(point: ViewPoint) -> Pos2 {
    pos2(point.x, point.y)
}

/// Convert a view rectangle to an egui rectangle. A negative side is fixed.
pub(crate) fn rect_of(rect: &ViewRect) -> Rect {
    Rect::from_two_pos(pos2(rect.x, rect.y), pos2(rect.x + rect.w, rect.y + rect.h))
}

/// Draw a label with its lower-left corner at `at`.
fn label_at(painter: &Painter, at: Pos2, text: &str, colour: Color32) {
    painter.text(at, Align2::LEFT_BOTTOM, text, font(), colour);
}

/// Draw all items of the overlay. An overlay with alpha 0 draws nothing.
pub fn paint_overlay(painter: &Painter, overlay: &Overlay) {
    if overlay.alpha <= 0.0 {
        return;
    }
    for item in &overlay.items {
        paint_item(painter, item, overlay.alpha);
    }
}

/// Send the item to the painter of its group. Each match has 3 arms or less, so CC stays at 4.
fn paint_item(painter: &Painter, item: &Item, alpha: f32) {
    match item {
        Item::Polygon { .. } | Item::MaskSpans { .. } => paint_mask(painter, item, alpha),
        Item::Box { .. } | Item::Text { .. } => paint_framed(painter, item, alpha),
        _ => paint_mark(painter, item, alpha),
    }
}

fn paint_mask(painter: &Painter, item: &Item, alpha: f32) {
    match item {
        Item::Polygon { points, colour } => paint_polygon(painter, points, *colour, alpha),
        Item::MaskSpans { spans, colour } => paint_mask_spans(painter, spans, *colour, alpha),
        _ => {}
    }
}

fn paint_framed(painter: &Painter, item: &Item, alpha: f32) {
    match item {
        Item::Box {
            rect,
            label,
            colour,
        } => paint_box(painter, rect, label, *colour, alpha),
        Item::Text { rect, string, .. } => paint_text(painter, rect, string, alpha),
        _ => {}
    }
}

fn paint_mark(painter: &Painter, item: &Item, alpha: f32) {
    match item {
        Item::Point { pos, label, colour } => paint_point(painter, *pos, label, *colour, alpha),
        Item::Line { from, to, label } => paint_line(painter, *from, *to, label, alpha),
        _ => {}
    }
}

/// Draw a box with a 2 px stroke and its label above it.
pub fn paint_box(painter: &Painter, rect: &ViewRect, label: &str, colour: Rgb, alpha: f32) {
    let area = rect_of(rect);
    let colour = tint(colour, 255, alpha);
    painter.rect_stroke(
        area,
        0.0,
        Stroke::new(BOX_STROKE, colour),
        StrokeKind::Inside,
    );
    label_at(painter, area.min, label, colour);
}

/// Draw a polygon mask with a light fill and a thin outline.
///
/// egui fills only convex shapes right. A concave polygon can show fill errors.
pub fn paint_polygon(painter: &Painter, points: &[ViewPoint], colour: Rgb, alpha: f32) {
    let corners = points.iter().copied().map(pos).collect();
    let fill = tint(colour, MASK_FILL_ALPHA, alpha);
    let stroke = Stroke::new(1.0, tint(colour, 255, alpha));
    painter.add(Shape::convex_polygon(corners, fill, stroke));
}

/// Draw a bitmap mask: one filled rectangle for each run.
pub fn paint_mask_spans(painter: &Painter, spans: &[ViewRect], colour: Rgb, alpha: f32) {
    let fill = tint(colour, MASK_FILL_ALPHA, alpha);
    for span in spans {
        painter.rect_filled(rect_of(span), 0.0, fill);
    }
}

/// Draw a point as a dot with its label.
pub fn paint_point(painter: &Painter, at: ViewPoint, label: &str, colour: Rgb, alpha: f32) {
    let centre = pos(at);
    let colour = tint(colour, 255, alpha);
    painter.circle_filled(centre, POINT_RADIUS, colour);
    label_at(
        painter,
        centre + vec2(POINT_RADIUS, -POINT_RADIUS),
        label,
        colour,
    );
}

/// Draw an OCR text box with a dashed thin stroke, and the string above it.
pub fn paint_text(painter: &Painter, rect: &ViewRect, string: &str, alpha: f32) {
    let area = rect_of(rect);
    let path = [
        area.left_top(),
        area.right_top(),
        area.right_bottom(),
        area.left_bottom(),
        area.left_top(),
    ];
    let colour = tint(TEXT_COLOUR, 255, alpha);
    painter.extend(Shape::dashed_line(
        &path,
        Stroke::new(TEXT_STROKE, colour),
        4.0,
        3.0,
    ));
    label_at(painter, area.min, string, colour);
}

/// Draw a relation as a line with its name at the middle.
pub fn paint_line(painter: &Painter, from: ViewPoint, to: ViewPoint, label: &str, alpha: f32) {
    let colour = tint(TEXT_COLOUR, 255, alpha);
    let (a, b) = (pos(from), pos(to));
    painter.line_segment([a, b], Stroke::new(1.5, colour));
    painter.text(a.lerp(b, 0.5), Align2::CENTER_CENTER, label, font(), colour);
}

/// Draw the notes in a translucent block at the bottom-left of the video.
///
/// Nothing is drawn for an empty list or for alpha 0.
pub fn paint_notes(ui: &Ui, video: Rect, notes: &[String], alpha: f32) {
    if notes.is_empty() || alpha <= 0.0 {
        return;
    }
    let painter = ui.painter();
    let text_colour = tint(NOTES_COLOUR, 255, alpha);
    let wrap = (video.width() * 0.5 - 2.0 * NOTES_MARGIN).max(1.0);
    let galley = painter.layout(notes.join("\n"), font(), text_colour, wrap);
    let corner = video.left_bottom() + vec2(NOTES_MARGIN, -NOTES_MARGIN);
    let block = Align2::LEFT_BOTTOM.anchor_size(corner, galley.size());
    let back = tint(NOTES_BACK, NOTES_BACK_ALPHA, alpha);
    painter.rect_filled(block.expand(4.0), 3.0, back);
    painter.galley(block.min, galley, text_colour);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{count, run_shapes, texts};
    use egui::Context;

    const RED: Rgb = Rgb(200, 10, 10);

    fn view(x: f32, y: f32, w: f32, h: f32) -> ViewRect {
        ViewRect { x, y, w, h }
    }

    fn at(x: f32, y: f32) -> ViewPoint {
        ViewPoint { x, y }
    }

    /// Run a painter function headless and return its shapes.
    fn shapes(draw: impl Fn(&Painter)) -> Vec<Shape> {
        run_shapes(&Context::default(), |ui| draw(ui.painter()))
    }

    fn overlay(items: Vec<Item>, alpha: f32) -> Overlay {
        Overlay {
            alpha,
            items,
            notes: Vec::new(),
        }
    }

    #[test]
    fn box_has_a_two_pixel_stroke_and_a_label_above() {
        let found = shapes(|p| paint_box(p, &view(10.0, 20.0, 100.0, 50.0), "tree 0.55", RED, 1.0));
        let Some(Shape::Rect(rect)) = found.first() else {
            panic!("no rectangle: {found:?}");
        };
        assert_eq!(rect.stroke.width, 2.0);
        assert_eq!(
            rect.rect,
            Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 50.0))
        );
        assert_eq!(texts(&found), ["tree 0.55"]);
        let Some(Shape::Text(label)) = found.get(1) else {
            panic!("no label");
        };
        assert!(label.pos.y < 20.0, "label lies above the box");
    }

    #[test]
    fn box_with_a_negative_size_is_fixed() {
        let found = shapes(|p| paint_box(p, &view(110.0, 70.0, -100.0, -50.0), "", RED, 1.0));
        let Some(Shape::Rect(rect)) = found.first() else {
            panic!("no rectangle");
        };
        assert_eq!(rect.rect.min, pos2(10.0, 20.0));
    }

    #[test]
    fn polygon_has_a_light_fill_scaled_by_alpha() {
        let corners = [at(0.0, 0.0), at(10.0, 0.0), at(5.0, 8.0)];
        let found = shapes(|p| paint_polygon(p, &corners, RED, 0.5));
        let Some(Shape::Path(path)) = found.first() else {
            panic!("no path: {found:?}");
        };
        assert_eq!(path.points.len(), 3);
        assert_eq!(path.fill.a(), 32);
    }

    #[test]
    fn mask_spans_give_one_filled_rectangle_each() {
        let spans = [view(0.0, 0.0, 10.0, 2.0), view(0.0, 2.0, 4.0, 2.0)];
        let found = shapes(|p| paint_mask_spans(p, &spans, RED, 1.0));
        assert_eq!(count(&found, |s| matches!(s, Shape::Rect(_))), 2);
        let Some(Shape::Rect(rect)) = found.first() else {
            panic!("no rectangle");
        };
        assert_eq!(rect.fill.a(), MASK_FILL_ALPHA);
    }

    #[test]
    fn point_is_a_dot_with_a_label() {
        let found = shapes(|p| paint_point(p, at(50.0, 60.0), "nose", RED, 1.0));
        assert_eq!(count(&found, |s| matches!(s, Shape::Circle(_))), 1);
        assert_eq!(texts(&found), ["nose"]);
    }

    #[test]
    fn text_box_is_dashed_thin_with_the_string_above() {
        let found = shapes(|p| paint_text(p, &view(10.0, 30.0, 80.0, 20.0), "STOP", 1.0));
        assert_eq!(texts(&found), ["STOP"]);
        let dashes = count(&found, |s| matches!(s, Shape::LineSegment { .. }));
        assert!(dashes > 4, "dashed outline, got {dashes} segments");
        assert!(found.iter().all(|s| match s {
            Shape::LineSegment { stroke, .. } => stroke.width <= 1.0,
            _ => true,
        }));
    }

    #[test]
    fn relation_is_a_line_with_its_name() {
        let found = shapes(|p| paint_line(p, at(0.0, 0.0), at(100.0, 40.0), "attached_to", 1.0));
        assert_eq!(count(&found, |s| matches!(s, Shape::LineSegment { .. })), 1);
        assert_eq!(texts(&found), ["attached_to"]);
    }

    #[test]
    fn overlay_paints_every_item_kind() {
        let items = vec![
            Item::Box {
                rect: view(0.0, 0.0, 9.0, 9.0),
                label: "b".into(),
                colour: RED,
            },
            Item::Polygon {
                points: vec![at(0.0, 0.0), at(5.0, 0.0), at(5.0, 5.0)],
                colour: RED,
            },
            Item::MaskSpans {
                spans: vec![view(0.0, 0.0, 3.0, 1.0)],
                colour: RED,
            },
            Item::Point {
                pos: at(4.0, 4.0),
                label: "p".into(),
                colour: RED,
            },
            Item::Text {
                rect: view(1.0, 1.0, 20.0, 8.0),
                string: "T".into(),
                score: None,
            },
            Item::Line {
                from: at(0.0, 0.0),
                to: at(9.0, 9.0),
                label: "l".into(),
            },
        ];
        let found = shapes(|p| paint_overlay(p, &overlay(items.clone(), 1.0)));
        assert_eq!(texts(&found), ["b", "p", "T", "l"]);
        assert_eq!(count(&found, |s| matches!(s, Shape::Path(_))), 1);
        assert_eq!(count(&found, |s| matches!(s, Shape::Circle(_))), 1);
    }

    #[test]
    fn overlay_with_alpha_zero_paints_nothing() {
        let item = Item::Point {
            pos: at(4.0, 4.0),
            label: "p".into(),
            colour: RED,
        };
        let found = shapes(|p| paint_overlay(p, &overlay(vec![item.clone()], 0.0)));
        assert_eq!(found.len(), 0);
    }

    #[test]
    fn item_functions_ignore_items_of_the_other_group() {
        let point = Item::Point {
            pos: at(4.0, 4.0),
            label: "p".into(),
            colour: RED,
        };
        let boxed = Item::Box {
            rect: view(0.0, 0.0, 9.0, 9.0),
            label: "b".into(),
            colour: RED,
        };
        assert_eq!(shapes(|p| paint_mask(p, &point, 1.0)).len(), 0);
        assert_eq!(shapes(|p| paint_framed(p, &point, 1.0)).len(), 0);
        assert_eq!(shapes(|p| paint_mark(p, &boxed, 1.0)).len(), 0);
    }

    #[test]
    fn tint_multiplies_the_alpha_and_cuts_out_of_range_values() {
        let cases = [
            (255, 1.0, 255),
            (255, 0.5, 128),
            (64, 0.5, 32),
            (255, 0.0, 0),
            (255, 2.0, 255),
            (255, -1.0, 0),
        ];
        for (base, alpha, expected) in cases {
            assert_eq!(
                tint(RED, base, alpha).a(),
                expected,
                "base {base} alpha {alpha}"
            );
        }
    }

    fn notes_shapes(notes: &[&str], alpha: f32) -> Vec<Shape> {
        let notes: Vec<String> = notes.iter().map(ToString::to_string).collect();
        let video = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        run_shapes(&Context::default(), |ui| {
            paint_notes(ui, video, &notes, alpha);
        })
    }

    #[test]
    fn notes_sit_in_a_block_at_the_bottom_left() {
        let found = notes_shapes(&["setting: street", "p=0.91"], 1.0);
        let Some(Shape::Rect(back)) = found.first() else {
            panic!("no block: {found:?}");
        };
        assert!(back.fill.a() > 0 && back.fill.a() < 255, "translucent");
        assert!(back.rect.left() < 20.0 && back.rect.bottom() > 280.0);
        assert_eq!(texts(&found), ["setting: street\np=0.91"]);
    }

    #[test]
    fn notes_draw_nothing_when_empty_or_faded_out() {
        assert_eq!(notes_shapes(&[], 1.0).len(), 0);
        assert_eq!(notes_shapes(&["a"], 0.0).len(), 0);
    }
}
