//! The video area: the frame, letterboxed, with the overlay on top.

use egui::{
    Color32, ColorImage, Context, Rect, Sense, TextureHandle, TextureOptions, Ui, Vec2, pos2,
};
use lens_core::overlay::{DrawOptions, Overlay, ViewRect, build_overlay, fit_rect};
use lens_pipeline::{Detection, Frame};

use crate::DrawToggles;
use crate::paint::{paint_notes, paint_overlay};

/// Name of the video texture.
const TEXTURE_NAME: &str = "video";

/// Convert an egui rectangle to a view rectangle.
fn view_of(rect: Rect) -> ViewRect {
    ViewRect {
        x: rect.min.x,
        y: rect.min.y,
        w: rect.width(),
        h: rect.height(),
    }
}

fn rect_of(view: &ViewRect) -> Rect {
    Rect::from_min_size(pos2(view.x, view.y), Vec2::new(view.w, view.h))
}

/// Make the draw options from the toggles. The fade settings keep their defaults.
fn options_of(toggles: DrawToggles) -> DrawOptions {
    DrawOptions {
        boxes: toggles.boxes,
        masks: toggles.masks,
        points: toggles.points,
        text: toggles.text,
        relations: toggles.relations,
        reasoning: toggles.reasoning,
        scene: toggles.scene,
        form: toggles.form,
        ..DrawOptions::default()
    }
}

/// Build the overlay of a detection. A missing detection or a failed run gives `None`.
fn overlay_for(
    detection: Option<&Detection>,
    view: &ViewRect,
    toggles: DrawToggles,
    now_ms: u64,
) -> Option<Overlay> {
    let detection = detection?;
    let output = detection.output.as_ref().ok()?;
    let options = options_of(toggles);
    Some(build_overlay(
        output,
        view,
        &options,
        detection.age_ms(now_ms),
    ))
}

/// Draw the frame letterboxed in the free area, and the overlay on top. Return the video area.
///
/// This function calls no model code. It only draws what the detection holds.
pub fn video_ui(
    ui: &mut Ui,
    texture: &TextureHandle,
    frame_size: Vec2,
    detection: Option<&Detection>,
    now_ms: u64,
    toggles: &DrawToggles,
) -> Rect {
    let free = ui.available_size();
    let (response, painter) = ui.allocate_painter(free, Sense::hover());
    let fitted = fit_rect(frame_size.x, frame_size.y, view_of(response.rect));
    let video = rect_of(&fitted);
    let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), video, whole, Color32::WHITE);
    if let Some(overlay) = overlay_for(detection, &fitted, *toggles, now_ms) {
        paint_overlay(&painter, &overlay);
        paint_notes(ui, video, &overlay.notes, overlay.alpha);
    }
    video
}

/// Copy a frame to a texture. Create the texture, or update the one that the caller holds.
pub fn upload_frame(ctx: &Context, frame: &Frame, texture: Option<TextureHandle>) -> TextureHandle {
    let size = [frame.width as usize, frame.height as usize];
    let image = color_image(size, &frame.rgb);
    match texture {
        Some(mut handle) => {
            handle.set(image, TextureOptions::LINEAR);
            handle
        }
        None => ctx.load_texture(TEXTURE_NAME, image, TextureOptions::LINEAR),
    }
}

/// Convert packed RGB to an image. A short buffer is filled with black, so this never panics.
fn color_image(size: [usize; 2], rgb: &[u8]) -> ColorImage {
    let pixels = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| Color32::from_rgb(r, g, b))
        .chain(std::iter::repeat(Color32::BLACK))
        .take(size[0].saturating_mul(size[1]))
        .collect();
    ColorImage::new(size, pixels)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::run_shapes;
    use egui::Shape;
    use lens_core::parse::parse_output;
    use lens_core::task::TaskRequest;
    use std::collections::BTreeMap;

    const FIXTURE: &str = include_str!("../../lens-core/tests/data/mirage_raw_outputs.json");
    const CAPTURED_MS: u64 = 10_000;

    /// Make a gradient frame. It is generated, not a photo.
    fn gradient(width: u32, height: u32) -> Frame {
        let rgb: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                [
                    u8::try_from(i % 256).unwrap_or(0),
                    u8::try_from(i / 7 % 256).unwrap_or(0),
                    90,
                ]
            })
            .collect();
        Frame::new(1, width, height, rgb.into(), CAPTURED_MS).unwrap()
    }

    /// Make a detection from a run of the real fixture, captured at `CAPTURED_MS`.
    fn detection(run: &str) -> Detection {
        let mut runs: BTreeMap<String, serde_json::Value> = serde_json::from_str(FIXTURE).unwrap();
        let result = runs.remove(run).unwrap()["result"].to_string();
        Detection {
            frame_id: 1,
            frame_captured_ms: CAPTURED_MS,
            started_ms: CAPTURED_MS + 10,
            finished_ms: CAPTURED_MS + 200,
            request: TaskRequest::default(),
            output: Ok(parse_output(&result).unwrap()),
        }
    }

    fn none_on() -> DrawToggles {
        DrawToggles {
            boxes: false,
            masks: false,
            points: false,
            text: false,
            relations: false,
            reasoning: false,
            scene: false,
            form: false,
        }
    }

    /// Run `video_ui` headless. `age_ms` is the age of the result.
    fn draw(detection: Option<&Detection>, age_ms: u64, toggles: DrawToggles) -> Vec<Shape> {
        let ctx = Context::default();
        let frame = gradient(64, 48);
        let mut texture = None;
        run_shapes(&ctx, |ui| {
            let handle = upload_frame(ui.ctx(), &frame, texture.take());
            let size = Vec2::new(64.0, 48.0);
            let now = CAPTURED_MS + age_ms;
            video_ui(ui, &handle, size, detection, now, &toggles);
            texture = Some(handle);
        })
    }

    fn rects_with_stroke(shapes: &[Shape], width: f32) -> Vec<&egui::epaint::RectShape> {
        let mut found = Vec::new();
        for shape in shapes {
            if let Shape::Rect(r) = shape
                && (r.stroke.width - width).abs() < 0.01
            {
                found.push(r);
            }
        }
        found
    }

    fn texts(shapes: &[Shape]) -> Vec<String> {
        let text = |s: &Shape| match s {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        };
        shapes.iter().filter_map(text).collect()
    }

    fn count(shapes: &[Shape], keep: fn(&Shape) -> bool) -> usize {
        shapes.iter().filter(|s| keep(s)).count()
    }

    #[test]
    fn draws_a_rectangle_for_each_box() {
        let found = draw(
            Some(&detection("01_default_full")),
            0,
            DrawToggles::default(),
        );
        assert_eq!(rects_with_stroke(&found, 2.0).len(), 7);
    }

    #[test]
    fn draws_the_ocr_string_as_text() {
        let found = draw(
            Some(&detection("01_default_full")),
            0,
            DrawToggles::default(),
        );
        assert!(
            texts(&found).contains(&"ARRÉT".to_owned()),
            "{:?}",
            texts(&found)
        );
    }

    #[test]
    fn draws_polygon_masks_only_when_masks_are_on() {
        let run = detection("03_masks_polygons");
        let on = draw(Some(&run), 0, DrawToggles::default());
        assert!(count(&on, |s| matches!(s, Shape::Path(_))) > 0);
        let off = draw(
            Some(&run),
            0,
            DrawToggles {
                masks: false,
                ..DrawToggles::default()
            },
        );
        assert_eq!(count(&off, |s| matches!(s, Shape::Path(_))), 0);
    }

    #[test]
    fn draws_bitmap_masks_as_filled_runs() {
        let run = detection("05_masks_bitmap");
        let found = draw(Some(&run), 0, DrawToggles::default());
        let fills = count(&found, |s| matches!(s, Shape::Rect(r) if r.fill.a() > 0));
        assert!(fills > 100, "got {fills} filled runs");
    }

    #[test]
    fn draws_points() {
        let found = draw(
            Some(&detection("06_points_position_count")),
            0,
            DrawToggles::default(),
        );
        assert!(count(&found, |s| matches!(s, Shape::Circle(_))) > 0);
    }

    #[test]
    fn draws_a_line_for_a_relation() {
        let found = draw(
            Some(&detection("09_relations_events")),
            0,
            DrawToggles::default(),
        );
        assert!(
            count(
                &found,
                |s| matches!(s, Shape::LineSegment { stroke, .. } if stroke.width > 1.0)
            ) > 0
        );
    }

    #[test]
    fn shows_reasoning_scene_and_form_notes() {
        let all = DrawToggles::default();
        let reasoning = draw(Some(&detection("10_reasoning")), 0, all);
        assert!(
            texts(&reasoning).iter().any(|t| t.contains("lang: en")),
            "reasoning"
        );
        let scene = draw(Some(&detection("08_scene")), 0, all);
        assert!(
            texts(&scene).iter().any(|t| t.contains("sky: blue")),
            "scene"
        );
        let form = draw(Some(&detection("f1_choice")), 0, all);
        assert!(
            texts(&form)
                .iter()
                .any(|t| t.contains("sign: stop (p=0.76)")),
            "form"
        );
    }

    #[test]
    fn draws_only_the_frame_when_all_toggles_are_off() {
        let found = draw(Some(&detection("01_default_full")), 0, none_on());
        assert!(
            found.iter().all(|s| matches!(s, Shape::Mesh(_))),
            "{found:?}"
        );
        assert_eq!(found.len(), 1);
    }

    #[test]
    fn draws_only_the_frame_without_a_detection_or_after_a_failed_run() {
        let mut failed = detection("01_default_full");
        failed.output = Err("engine failed".to_owned());
        for run in [None, Some(&failed)] {
            let found = draw(run, 0, DrawToggles::default());
            assert_eq!(found.len(), 1);
        }
    }

    #[test]
    fn overlay_fades_with_the_age_of_the_result() {
        let run = detection("01_default_full");
        let alpha_at = |age| {
            let found = draw(Some(&run), age, DrawToggles::default());
            rects_with_stroke(&found, 2.0)
                .first()
                .map(|r| r.stroke.color.a())
        };
        assert_eq!(alpha_at(1000), Some(255));
        let half = alpha_at(1500).unwrap();
        assert!((120..=135).contains(&half), "half alpha, got {half}");
        assert_eq!(alpha_at(2500), None);
        let faded = draw(Some(&run), 2500, DrawToggles::default());
        assert_eq!(faded.len(), 1, "only the frame stays");
    }

    #[test]
    fn frame_is_letterboxed_in_the_free_area() {
        let ctx = Context::default();
        let frame = gradient(64, 16);
        let mut area = None;
        run_shapes(&ctx, |ui| {
            let handle = upload_frame(ui.ctx(), &frame, None);
            let size = Vec2::new(64.0, 16.0);
            area = Some(video_ui(
                ui,
                &handle,
                size,
                None,
                0,
                &DrawToggles::default(),
            ));
        });
        let video = area.unwrap();
        assert!((video.aspect_ratio() - 4.0).abs() < 1e-3, "{video:?}");
        assert!(video.width() > 100.0);
    }

    #[test]
    fn options_follow_the_toggles_and_keep_the_fade_settings() {
        let options = options_of(DrawToggles {
            points: false,
            form: false,
            ..DrawToggles::default()
        });
        let expected = DrawOptions {
            points: false,
            form: false,
            ..DrawOptions::default()
        };
        assert_eq!(options, expected);
    }

    #[test]
    fn upload_creates_a_texture_of_the_frame_size_and_then_updates_it() {
        let ctx = Context::default();
        let first = upload_frame(&ctx, &gradient(8, 4), None);
        assert_eq!(first.resolution(), [8, 4]);
        let id = first.id();
        let second = upload_frame(&ctx, &gradient(6, 3), Some(first));
        assert_eq!((second.id(), second.resolution()), (id, [6, 3]));
    }

    #[test]
    fn short_buffer_gives_black_pixels_and_no_panic() {
        let image = color_image([2, 2], &[255, 0, 0, 0, 255, 0, 1]);
        assert_eq!(image.resolution(), [2, 2]);
        assert_eq!(image.pixels()[0], Color32::from_rgb(255, 0, 0));
        assert_eq!(image.pixels()[3], Color32::BLACK);
    }
}
