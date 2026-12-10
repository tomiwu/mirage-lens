//! Helpers for the headless painter tests.

use egui::{Context, RawInput, Rect, Shape, Ui, pos2, vec2};

/// Size of the test screen.
pub const SCREEN: [f32; 2] = [800.0, 600.0];

/// Run one headless pass of `ui_fn` and return all shapes, with nested lists flattened.
pub fn run_shapes(ctx: &Context, mut ui_fn: impl FnMut(&mut Ui)) -> Vec<Shape> {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(
            pos2(0.0, 0.0),
            vec2(SCREEN[0], SCREEN[1]),
        )),
        ..RawInput::default()
    };
    let mut output = ctx.run_ui(input, |ui| ui_fn(ui));
    output.textures_delta.clear();
    let mut flat = Vec::new();
    for clipped in output.shapes {
        flatten(clipped.shape, &mut flat);
    }
    flat
}

fn flatten(shape: Shape, out: &mut Vec<Shape>) {
    match shape {
        Shape::Vec(list) => list.into_iter().for_each(|s| flatten(s, out)),
        other => out.push(other),
    }
}
