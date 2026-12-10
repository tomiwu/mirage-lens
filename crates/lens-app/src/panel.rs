//! The side panel: draws a `PanelModel` and tells when the user changed it.

use egui::{Color32, ComboBox, DragValue, Slider, Ui};
use lens_core::task::{Field, MaskFormat, Preset, Section};

use crate::PanelModel;
use crate::draw::DRAW_ROWS;

/// Value that a slider shows while its setting is not set.
const SLIDER_START: f64 = 0.5;

/// Color of the error text.
const ERROR_COLOR: Color32 = Color32::from_rgb(220, 70, 70);

const PRESET_ROWS: [(Preset, &str); 3] = [
    (Preset::Fast, "Fast"),
    (Preset::Objects, "Objects"),
    (Preset::Full, "Full"),
];

const SECTION_ROWS: [(Section, &str); 7] = [
    (Section::Scene, "Scene"),
    (Section::Objects, "Objects"),
    (Section::Regions, "Regions"),
    (Section::Text, "Text"),
    (Section::Relations, "Relations"),
    (Section::Events, "Events"),
    (Section::Reasoning, "Reasoning"),
];

const FIELD_ROWS: [(Field, &str); 7] = [
    (Field::Bbox, "Box"),
    (Field::Score, "Score"),
    (Field::Mask, "Mask"),
    (Field::Point, "Point"),
    (Field::Position, "Position"),
    (Field::Description, "Description"),
    (Field::Count, "Count"),
];

const MASK_ROWS: [(Option<MaskFormat>, &str); 5] = [
    (None, "Engine default"),
    (Some(MaskFormat::Largest), "Largest polygon"),
    (Some(MaskFormat::Merged), "Merged polygon"),
    (Some(MaskFormat::Polygons), "All polygons"),
    (Some(MaskFormat::Bitmap), "Bitmap"),
];

/// Draw the task panel. Return `true` when the user changed something.
pub fn show_task_panel(ui: &mut Ui, model: &mut PanelModel) -> bool {
    let mut changed = preset_buttons(ui, model);
    changed |= check_rows(
        ui,
        "Sections",
        &SECTION_ROWS,
        PanelModel::has_section,
        |m, s| {
            m.toggle_section(s);
        },
        model,
    );
    changed |= check_rows(
        ui,
        "Fields",
        &FIELD_ROWS,
        PanelModel::has_field,
        |m, f| {
            m.toggle_field(f);
        },
        model,
    );
    changed |= mask_format_combo(ui, model);
    changed |= sliders(ui, model);
    changed |= language_box(ui, model);
    changed |= draw_checkboxes(ui, model);
    show_error(ui, model);
    changed
}

fn preset_buttons(ui: &mut Ui, model: &mut PanelModel) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        for (preset, label) in PRESET_ROWS {
            if ui.selectable_label(model.preset == preset, label).clicked() {
                model.apply_preset(preset);
                changed = true;
            }
        }
    });
    changed
}

/// Draw a checkbox for each row. `has` reads the state and `toggle` flips it.
fn check_rows<T: Copy>(
    ui: &mut Ui,
    title: &str,
    rows: &[(T, &str)],
    has: fn(&PanelModel, T) -> bool,
    toggle: fn(&mut PanelModel, T),
    model: &mut PanelModel,
) -> bool {
    ui.separator();
    ui.strong(title);
    let mut changed = false;
    for (item, label) in rows {
        let mut on = has(model, *item);
        if ui.checkbox(&mut on, *label).changed() {
            toggle(model, *item);
            changed = true;
        }
    }
    changed
}

fn mask_label(format: Option<MaskFormat>) -> &'static str {
    MASK_ROWS
        .iter()
        .find(|(value, _)| *value == format)
        .map_or("", |(_, label)| label)
}

/// Draw one selectable entry for each mask format. Return `true` on a click.
fn mask_entries(ui: &mut Ui, selected: &mut Option<MaskFormat>) -> bool {
    let mut clicked = false;
    for (value, label) in MASK_ROWS {
        clicked |= ui.selectable_value(selected, value, label).changed();
    }
    clicked
}

fn mask_format_combo(ui: &mut Ui, model: &mut PanelModel) -> bool {
    ui.separator();
    let mut selected = model.mask_format();
    let mut changed = false;
    ComboBox::from_label("Mask format")
        .selected_text(mask_label(selected))
        .show_ui(ui, |ui| changed = mask_entries(ui, &mut selected));
    model.set_mask_format(selected);
    changed
}

/// Draw a slider from 0 to 1. Return the new value when the user moved it.
fn unit_slider(ui: &mut Ui, label: &str, value: Option<f64>) -> Option<f64> {
    let mut shown = value.unwrap_or(SLIDER_START);
    let moved = ui
        .add(Slider::new(&mut shown, 0.0..=1.0).text(label))
        .changed();
    moved.then_some(shown)
}

fn conf_slider(ui: &mut Ui, model: &mut PanelModel) -> bool {
    let moved = unit_slider(ui, "Confidence", model.conf);
    model.conf = moved.or(model.conf);
    moved.is_some()
}

fn text_conf_slider(ui: &mut Ui, model: &mut PanelModel) -> bool {
    let moved = unit_slider(ui, "Text confidence", model.text_conf);
    model.text_conf = moved.or(model.text_conf);
    moved.is_some()
}

fn max_objects_box(ui: &mut Ui, model: &mut PanelModel) -> bool {
    let mut shown = model.max_objects.unwrap_or(0);
    let moved = ui
        .horizontal(|ui| {
            let label = ui.label("Max objects");
            ui.add(DragValue::new(&mut shown))
                .labelled_by(label.id)
                .changed()
        })
        .inner;
    model.max_objects = moved.then_some(shown).or(model.max_objects);
    moved
}

fn sliders(ui: &mut Ui, model: &mut PanelModel) -> bool {
    ui.separator();
    let mut changed = conf_slider(ui, model);
    changed |= text_conf_slider(ui, model);
    changed |= max_objects_box(ui, model);
    changed
}

fn language_box(ui: &mut Ui, model: &mut PanelModel) -> bool {
    ui.horizontal(|ui| {
        let label = ui.label("Language");
        ui.text_edit_singleline(&mut model.language)
            .labelled_by(label.id)
            .changed()
    })
    .inner
}

fn draw_checkboxes(ui: &mut Ui, model: &mut PanelModel) -> bool {
    ui.separator();
    ui.strong("Draw");
    let mut changed = false;
    for (label, access) in DRAW_ROWS {
        changed |= ui.checkbox(access(&mut model.draw), label).changed();
    }
    changed
}

fn show_error(ui: &mut Ui, model: &PanelModel) {
    if let Some(text) = model.error() {
        ui.colored_label(ERROR_COLOR, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    struct App {
        model: PanelModel,
        changed: bool,
    }

    fn harness(model: PanelModel) -> Harness<'static, App> {
        let mut harness = Harness::builder()
            .with_size(egui::vec2(360.0, 1000.0))
            .build_ui_state(
                |ui, app: &mut App| app.changed |= show_task_panel(ui, &mut app.model),
                App {
                    model,
                    changed: false,
                },
            );
        harness.run();
        harness
    }

    /// Run the panel after `act` and tell if the panel reported a change.
    fn changed_after(
        harness: &mut Harness<'static, App>,
        act: impl FnOnce(&Harness<'static, App>),
    ) -> bool {
        harness.state_mut().changed = false;
        act(harness);
        harness.run();
        harness.state().changed
    }

    #[test]
    fn untouched_panel_reports_no_change() {
        let mut harness = harness(PanelModel::default());
        assert!(!changed_after(&mut harness, |_| {}));
    }

    #[test]
    fn preset_button_applies_the_preset_and_reports_a_change() {
        let mut harness = harness(PanelModel::default());
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Full")
            .click()));
        assert_eq!(harness.state().model.preset, Preset::Full);
        assert!(harness.state().model.has_section(Section::Reasoning));
        assert_eq!(
            harness.state().model.mask_format(),
            Some(MaskFormat::Polygons)
        );
    }

    #[test]
    fn section_checkbox_toggles_the_section() {
        let mut harness = harness(PanelModel::default());
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Events")
            .click()));
        assert!(harness.state().model.has_section(Section::Events));
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Events")
            .click()));
        assert!(!harness.state().model.has_section(Section::Events));
    }

    #[test]
    fn field_checkbox_toggles_the_field() {
        let mut harness = harness(PanelModel::default());
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Mask")
            .click()));
        assert!(harness.state().model.has_field(Field::Mask));
    }

    #[test]
    fn draw_checkbox_toggles_the_draw_option() {
        let mut harness = harness(PanelModel::default());
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Boxes")
            .click()));
        assert!(!harness.state().model.draw.boxes);
    }

    #[test]
    fn mask_format_combo_sets_the_format() {
        let mut harness = harness(PanelModel::default());
        assert!(!changed_after(&mut harness, |h| h
            .get_by_role(Role::ComboBox)
            .click()));
        assert!(changed_after(&mut harness, |h| h
            .get_by_label("Bitmap")
            .click()));
        assert_eq!(
            harness.state().model.mask_format(),
            Some(MaskFormat::Bitmap)
        );
    }

    #[test]
    fn mask_label_names_each_row() {
        assert_eq!(mask_label(None), "Engine default");
        assert_eq!(mask_label(Some(MaskFormat::Merged)), "Merged polygon");
    }

    #[test]
    fn sliders_set_the_thresholds() {
        let mut harness = harness(PanelModel::default());
        for label in ["Confidence", "Text confidence"] {
            let node = harness.get_by_role_and_label(Role::Slider, label);
            node.focus();
            harness.run();
            assert!(
                changed_after(&mut harness, |h| h.key_press(egui::Key::ArrowRight)),
                "{label}"
            );
        }
        assert!(harness.state().model.conf.is_some());
        assert!(harness.state().model.text_conf.is_some());
    }

    #[test]
    fn language_box_edits_the_language() {
        let mut harness = harness(PanelModel::default());
        harness.get_by_role(Role::TextInput).focus();
        harness.run();
        assert!(changed_after(&mut harness, |h| h
            .event(egui::Event::Text("pl".to_owned()))));
        assert_eq!(harness.state().model.language, "pl");
    }

    #[test]
    fn max_objects_box_sets_the_limit() {
        let mut harness = harness(PanelModel::default());
        harness
            .get_by_role_and_label(Role::SpinButton, "Max objects")
            .click();
        harness.run();
        harness.state_mut().changed = false;
        harness.event(egui::Event::Text("5".to_owned()));
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
        assert!(harness.state().changed);
        assert_eq!(harness.state().model.max_objects, Some(5));
    }

    #[test]
    fn panel_shows_the_error_text() {
        let mut model = PanelModel::default();
        model.set_error("conf is bad".to_owned());
        let harness = harness(model);
        assert!(harness.query_by_label("conf is bad").is_some());
        let harness = self::harness(PanelModel::default());
        assert!(harness.query_by_label("conf is bad").is_none());
    }
}
