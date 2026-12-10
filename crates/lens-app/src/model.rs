//! The choices of the user in the task panel, and the request that they make.

use lens_core::task::{
    Field, Form, MaskFormat, Preset, Section, TaskError, TaskOptions, TaskRequest,
};

/// One field of the form that the user builds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormField {
    /// Pick one of the values.
    Choice {
        /// Field name.
        name: String,
        /// Allowed values.
        options: Vec<String>,
    },
    /// An integer from `min` to `max`.
    Count {
        /// Field name.
        name: String,
        /// Smallest value.
        min: i64,
        /// Largest value.
        max: i64,
    },
    /// A text with a maximum length.
    Text {
        /// Field name.
        name: String,
        /// Maximum length.
        max_length: u32,
    },
    /// The box of an earlier choice field.
    Bbox {
        /// Field name.
        name: String,
        /// Name of the earlier choice field.
        of: String,
    },
}

impl FormField {
    /// Add this field to a form.
    fn add_to(&self, form: Form) -> Result<Form, TaskError> {
        match self {
            Self::Count { name, min, max } => form.count(name, *min, *max),
            Self::Bbox { name, of } => form.bbox(name, of),
            unchecked => Ok(unchecked.add_unchecked(form)),
        }
    }

    /// Add a `Choice` or a `Text` field. These kinds cannot fail. `add_to` adds the other kinds.
    fn add_unchecked(&self, form: Form) -> Form {
        match self {
            Self::Choice { name, options } => form.choice(name, options.iter().cloned()),
            Self::Text { name, max_length } => form.text(name, *max_length),
            Self::Count { .. } | Self::Bbox { .. } => form,
        }
    }
}

/// The sections, fields and mask format of a preset.
type PresetValues = (&'static [Section], &'static [Field], Option<MaskFormat>);

/// The values that a preset sets. A test checks them against `TaskOptions::preset`.
fn preset_values(preset: Preset) -> PresetValues {
    match preset {
        Preset::Fast => (&[Section::Scene], &[], None),
        Preset::Objects => (&[Section::Objects], &[Field::Bbox, Field::Score], None),
        Preset::Full => (&Section::ALL, &Field::ALL, Some(MaskFormat::Polygons)),
    }
}

/// Add the item to the vector, or remove it when the vector has it.
fn toggle<T: PartialEq>(items: &mut Vec<T>, item: T) {
    let before = items.len();
    items.retain(|have| *have != item);
    if items.len() == before {
        items.push(item);
    }
}

/// Keep the items of `order` that `chosen` holds, in the order of `order`.
fn in_order<T: Copy + PartialEq>(order: &[T], chosen: &[T]) -> Vec<T> {
    order
        .iter()
        .copied()
        .filter(|item| chosen.contains(item))
        .collect()
}

/// Apply `set` when the value exists.
fn set_if<T>(
    options: TaskOptions,
    value: Option<T>,
    set: impl FnOnce(TaskOptions, T) -> TaskOptions,
) -> TaskOptions {
    match value {
        Some(value) => set(options, value),
        None => options,
    }
}

/// Apply a checked `set` when the value exists.
fn try_set<T>(
    options: TaskOptions,
    value: Option<T>,
    set: impl FnOnce(TaskOptions, T) -> Result<TaskOptions, TaskError>,
) -> Result<TaskOptions, TaskError> {
    match value {
        Some(value) => set(options, value),
        None => Ok(options),
    }
}

/// Turn an empty vector into `None`.
fn non_empty<T>(items: Vec<T>) -> Option<Vec<T>> {
    (!items.is_empty()).then_some(items)
}

/// The user's choices in the task panel.
#[derive(Debug, Clone, PartialEq)]
pub struct PanelModel {
    /// The preset that the user applied last.
    pub preset: Preset,
    sections: Vec<Section>,
    fields: Vec<Field>,
    mask_format: Option<MaskFormat>,
    /// Confidence threshold. `None` leaves it to the engine.
    pub conf: Option<f64>,
    /// Text confidence threshold. `None` leaves it to the engine.
    pub text_conf: Option<f64>,
    /// Maximum count of objects. `None` leaves it to the engine.
    pub max_objects: Option<u32>,
    /// Language code, for example `en`. An empty text leaves it to the engine.
    pub language: String,
    /// Fields of the form. An empty list means no form.
    pub form_fields: Vec<FormField>,
    /// Which overlay element kinds to draw.
    pub draw: crate::DrawToggles,
    error: Option<String>,
}

impl Default for PanelModel {
    /// The `Objects` preset, no thresholds, no form.
    fn default() -> Self {
        let mut model = Self {
            preset: Preset::Objects,
            sections: Vec::new(),
            fields: Vec::new(),
            mask_format: None,
            conf: None,
            text_conf: None,
            max_objects: None,
            language: String::new(),
            form_fields: Vec::new(),
            draw: crate::DrawToggles::default(),
            error: None,
        };
        model.apply_preset(Preset::Objects);
        model
    }
}

impl PanelModel {
    /// Set the sections, the fields and the mask format of a preset.
    pub fn apply_preset(&mut self, preset: Preset) {
        let (sections, fields, mask_format) = preset_values(preset);
        self.preset = preset;
        self.sections = sections.to_vec();
        self.fields = fields.to_vec();
        self.mask_format = mask_format;
    }

    /// Turn a section on or off.
    pub fn toggle_section(&mut self, section: Section) {
        toggle(&mut self.sections, section);
    }

    /// Turn a field on or off.
    pub fn toggle_field(&mut self, field: Field) {
        toggle(&mut self.fields, field);
    }

    /// Tell if a section is on.
    pub fn has_section(&self, section: Section) -> bool {
        self.sections.contains(&section)
    }

    /// Tell if a field is on.
    pub fn has_field(&self, field: Field) -> bool {
        self.fields.contains(&field)
    }

    /// Choose the mask format. `None` leaves it to the engine.
    pub fn set_mask_format(&mut self, mask_format: Option<MaskFormat>) {
        self.mask_format = mask_format;
    }

    /// The chosen mask format.
    pub fn mask_format(&self) -> Option<MaskFormat> {
        self.mask_format
    }

    /// The text of the last rejected request, if any.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Show an error text in the panel.
    pub fn set_error(&mut self, text: String) {
        self.error = Some(text);
    }

    /// Remove the error text.
    pub fn clear_error(&mut self) {
        self.error = None;
    }

    fn base_options(&self) -> TaskOptions {
        let sections = non_empty(in_order(&Section::ALL, &self.sections));
        let fields = non_empty(in_order(&Field::ALL, &self.fields));
        let options = set_if(TaskOptions::new(), sections, TaskOptions::with_sections);
        let options = set_if(options, fields, TaskOptions::with_fields);
        let options = set_if(options, self.mask_format, TaskOptions::with_mask_format);
        set_if(options, self.max_objects, TaskOptions::with_max_objects)
    }

    fn to_options(&self) -> Result<TaskOptions, TaskError> {
        let language = (!self.language.is_empty()).then_some(self.language.as_str());
        let options = try_set(self.base_options(), self.conf, TaskOptions::with_conf)?;
        let options = try_set(options, self.text_conf, TaskOptions::with_text_conf)?;
        try_set(options, language, TaskOptions::with_language)
    }

    fn to_form(&self) -> Result<Option<Form>, TaskError> {
        let form = self
            .form_fields
            .iter()
            .try_fold(Form::new(), |form, field| field.add_to(form))?;
        Ok((!self.form_fields.is_empty()).then_some(form))
    }

    /// Make the request that the choices describe.
    pub fn to_request(&self) -> Result<TaskRequest, TaskError> {
        Ok(TaskRequest {
            options: self.to_options()?,
            form: self.to_form()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRESETS: [Preset; 3] = [Preset::Fast, Preset::Objects, Preset::Full];

    fn request_json(model: &PanelModel) -> Result<(String, Option<String>), TaskError> {
        let request = model.to_request()?;
        Ok((
            request.options.to_json(),
            request.form.map(|form| form.to_json()),
        ))
    }

    fn with_form(form_fields: Vec<FormField>) -> PanelModel {
        PanelModel {
            form_fields,
            ..PanelModel::default()
        }
    }

    type Edit = fn(&mut PanelModel);

    fn text_field(name: &str) -> FormField {
        FormField::Text {
            name: name.to_owned(),
            max_length: 8,
        }
    }

    #[test]
    fn default_is_the_objects_preset() -> Result<(), TaskError> {
        let request = PanelModel::default().to_request()?;
        assert_eq!(request.options, TaskOptions::preset(Preset::Objects));
        assert!(request.form.is_none());
        Ok(())
    }

    #[test]
    fn each_preset_gives_the_same_request_as_task_options() -> Result<(), TaskError> {
        for preset in PRESETS {
            let mut model = PanelModel::default();
            model.apply_preset(preset);
            let request = model.to_request()?;
            assert_eq!(request.options, TaskOptions::preset(preset), "{preset:?}");
            assert_eq!(model.preset, preset);
        }
        Ok(())
    }

    #[test]
    fn applying_a_preset_replaces_earlier_toggles() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        model.toggle_section(Section::Text);
        model.set_mask_format(Some(MaskFormat::Bitmap));
        model.apply_preset(Preset::Objects);
        assert_eq!(
            model.to_request()?.options,
            TaskOptions::preset(Preset::Objects)
        );
        Ok(())
    }

    #[test]
    fn toggle_section_changes_the_json() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        let before = request_json(&model)?;
        model.toggle_section(Section::Text);
        assert!(model.has_section(Section::Text));
        let after = request_json(&model)?;
        assert_ne!(before, after);
        assert!(after.0.contains("text"));
        model.toggle_section(Section::Text);
        assert!(!model.has_section(Section::Text));
        assert_eq!(request_json(&model)?, before);
        Ok(())
    }

    #[test]
    fn toggle_field_changes_the_json() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        let before = request_json(&model)?;
        model.toggle_field(Field::Mask);
        assert!(model.has_field(Field::Mask));
        assert_ne!(request_json(&model)?, before);
        model.toggle_field(Field::Mask);
        assert!(!model.has_field(Field::Mask));
        assert_eq!(request_json(&model)?, before);
        Ok(())
    }

    #[test]
    fn sections_keep_output_order_whatever_the_toggle_order() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        model.toggle_section(Section::Scene);
        let expected = TaskOptions::new()
            .with_sections([Section::Scene, Section::Objects])
            .with_fields([Field::Bbox, Field::Score]);
        assert_eq!(model.to_request()?.options, expected);
        Ok(())
    }

    #[test]
    fn set_mask_format_changes_the_json() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        model.set_mask_format(Some(MaskFormat::Bitmap));
        assert_eq!(model.mask_format(), Some(MaskFormat::Bitmap));
        assert!(request_json(&model)?.0.contains("bitmap"));
        model.set_mask_format(None);
        assert!(!request_json(&model)?.0.contains("mask_format"));
        Ok(())
    }

    #[test]
    fn thresholds_limit_and_language_reach_the_options() -> Result<(), TaskError> {
        let model = PanelModel {
            conf: Some(0.4),
            text_conf: Some(0.6),
            max_objects: Some(7),
            language: "pl".to_owned(),
            ..PanelModel::default()
        };
        let json = request_json(&model)?.0;
        for part in [
            "\"conf\":0.4",
            "\"text_conf\":0.6",
            "\"max_objects\":7",
            "\"language\":\"pl\"",
        ] {
            assert!(json.contains(part), "{json} lacks {part}");
        }
        Ok(())
    }

    #[test]
    fn invalid_values_return_an_error() {
        let cases: [(Edit, &str); 3] = [
            (|m| m.conf = Some(1.5), "conf"),
            (|m| m.text_conf = Some(-0.1), "text_conf"),
            (|m| m.language = "English".to_owned(), "language"),
        ];
        for (edit, word) in cases {
            let mut model = PanelModel::default();
            edit(&mut model);
            let error = model.to_request().err().map(|e| e.to_string());
            assert!(error.is_some_and(|text| text.contains(word)), "{word}");
        }
    }

    #[test]
    fn a_form_field_list_makes_the_form() -> Result<(), TaskError> {
        let model = with_form(vec![
            FormField::Choice {
                name: "sign".to_owned(),
                options: vec!["stop".to_owned()],
            },
            FormField::Bbox {
                name: "where".to_owned(),
                of: "sign".to_owned(),
            },
            FormField::Count {
                name: "cars".to_owned(),
                min: 0,
                max: 5,
            },
            text_field("note"),
        ]);
        let expected = Form::new()
            .choice("sign", ["stop"])
            .bbox("where", "sign")?
            .count("cars", 0, 5)?
            .text("note", 8);
        assert_eq!(model.to_request()?.form, Some(expected));
        Ok(())
    }

    #[test]
    fn an_invalid_form_returns_an_error() {
        let model = with_form(vec![FormField::Bbox {
            name: "where".to_owned(),
            of: "sign".to_owned(),
        }]);
        assert!(matches!(
            model.to_request(),
            Err(TaskError::UnknownBboxSource { .. })
        ));
        let model = with_form(vec![FormField::Count {
            name: "n".to_owned(),
            min: 3,
            max: 1,
        }]);
        assert!(matches!(
            model.to_request(),
            Err(TaskError::InvalidCountRange { .. })
        ));
    }

    #[test]
    fn add_unchecked_leaves_the_checked_kinds_to_add_to() {
        let count = FormField::Count {
            name: "n".to_owned(),
            min: 0,
            max: 1,
        };
        assert_eq!(count.add_unchecked(Form::new()), Form::new());
    }

    #[test]
    fn a_form_with_no_sections_keeps_empty_options() -> Result<(), TaskError> {
        let mut model = PanelModel::default();
        model.toggle_section(Section::Objects);
        model.toggle_field(Field::Bbox);
        model.toggle_field(Field::Score);
        model.form_fields.push(text_field("note"));
        let (options, form) = request_json(&model)?;
        assert_eq!(options, "{}");
        assert!(form.is_some());
        Ok(())
    }

    #[test]
    fn error_text_is_kept_until_cleared() {
        let mut model = PanelModel::default();
        assert_eq!(model.error(), None);
        model.set_error("bad".to_owned());
        assert_eq!(model.error(), Some("bad"));
        model.clear_error();
        assert_eq!(model.error(), None);
    }
}
