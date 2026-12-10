//! Helpers for the headless painter tests.

use egui::{Context, RawInput, Rect, Shape, Ui, pos2, vec2};

/// Run one headless pass of `ui_fn` on an 800 x 600 screen and return all shapes.
pub fn run_shapes(ctx: &Context, ui_fn: impl FnMut(&mut Ui)) -> Vec<Shape> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0))),
        ..RawInput::default()
    };
    let mut output = ctx.run_ui(input, ui_fn);
    // epaint asserts if a texture delta is dropped without a clear.
    output.textures_delta.clear();
    output
        .shapes
        .into_iter()
        .map(|clipped| clipped.shape)
        .collect()
}

/// The strings of the text shapes.
pub fn texts(shapes: &[Shape]) -> Vec<String> {
    let text = |s: &Shape| match s {
        Shape::Text(t) => Some(t.galley.text().to_owned()),
        _ => None,
    };
    shapes.iter().filter_map(text).collect()
}

/// The number of shapes that `keep` accepts.
pub fn count(shapes: &[Shape], keep: fn(&Shape) -> bool) -> usize {
    shapes.iter().filter(|s| keep(s)).count()
}
