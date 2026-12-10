//! Task options: sections, fields, thresholds and presets.

use serde::Serialize;

use super::TaskError;

/// A part of the Mirage output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Section {
    /// Scene description.
    Scene,
    /// Detected objects.
    Objects,
    /// Detected regions.
    Regions,
    /// Text found in the image.
    Text,
    /// Relations between objects.
    Relations,
    /// Events in the scene.
    Events,
    /// Reasoning text.
    Reasoning,
}

impl Section {
    /// Every section, in output order.
    pub const ALL: [Section; 7] = [
        Section::Scene,
        Section::Objects,
        Section::Regions,
        Section::Text,
        Section::Relations,
        Section::Events,
        Section::Reasoning,
    ];
}

/// A field that Mirage writes for each object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Field {
    /// Bounding box.
    Bbox,
    /// Confidence score.
    Score,
    /// Segmentation mask.
    Mask,
    /// Center point.
    Point,
    /// Position word.
    Position,
    /// Description text.
    Description,
    /// Count of items.
    Count,
}

impl Field {
    /// Every field, in output order.
    pub const ALL: [Field; 7] = [
        Field::Bbox,
        Field::Score,
        Field::Mask,
        Field::Point,
        Field::Position,
        Field::Description,
        Field::Count,
    ];
}

/// The way Mirage writes a mask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MaskFormat {
    /// The largest polygon only.
    Largest,
    /// All polygons merged into one.
    Merged,
    /// All polygons.
    Polygons,
    /// A bitmap.
    Bitmap,
}

/// A ready set of options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// Section `scene` only.
    Fast,
    /// Section `objects` with the fields `bbox` and `score`.
    Objects,
    /// All sections and all fields, with polygon masks.
    Full,
}

/// Options of one Mirage run. A setting that is not set stays out of the JSON.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TaskOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    sections: Option<Vec<Section>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fields: Option<Vec<Field>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    conf: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_conf: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    iou: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask_tolerance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keyword_bias: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_objects: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_text_lines: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nms: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agnostic_nms: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mask_format: Option<MaskFormat>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    keywords: Option<Vec<String>>,
}

/// Check that a value is in 0.0..=1.0. A NaN is out of range.
fn check_unit(name: &'static str, value: f64) -> Result<f64, TaskError> {
    if (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        Err(TaskError::OutOfUnitRange { name, value })
    }
}

/// Tell if a text is a two-letter lower-case language code.
fn is_language_code(text: &str) -> bool {
    text.len() == 2 && text.bytes().all(|byte| byte.is_ascii_lowercase())
}

impl TaskOptions {
    /// Make options with no setting.
    pub fn new() -> Self {
        Self::default()
    }

    /// Make the options of a preset.
    pub fn preset(preset: Preset) -> Self {
        match preset {
            Preset::Fast => Self::new().with_sections([Section::Scene]),
            Preset::Objects => Self::new()
                .with_sections([Section::Objects])
                .with_fields([Field::Bbox, Field::Score]),
            Preset::Full => Self::new()
                .with_sections(Section::ALL)
                .with_fields(Field::ALL)
                .with_mask_format(MaskFormat::Polygons),
        }
    }

    /// Set the sections.
    #[must_use]
    pub fn with_sections(mut self, sections: impl IntoIterator<Item = Section>) -> Self {
        self.sections = Some(sections.into_iter().collect());
        self
    }

    /// Set the fields.
    #[must_use]
    pub fn with_fields(mut self, fields: impl IntoIterator<Item = Field>) -> Self {
        self.fields = Some(fields.into_iter().collect());
        self
    }

    /// Set the confidence threshold. It must be in 0.0..=1.0.
    pub fn with_conf(mut self, conf: f64) -> Result<Self, TaskError> {
        self.conf = Some(check_unit("conf", conf)?);
        Ok(self)
    }

    /// Set the text confidence threshold. It must be in 0.0..=1.0.
    pub fn with_text_conf(mut self, text_conf: f64) -> Result<Self, TaskError> {
        self.text_conf = Some(check_unit("text_conf", text_conf)?);
        Ok(self)
    }

    /// Set the intersection-over-union threshold. It must be in 0.0..=1.0.
    pub fn with_iou(mut self, iou: f64) -> Result<Self, TaskError> {
        self.iou = Some(check_unit("iou", iou)?);
        Ok(self)
    }

    /// Set the mask threshold. The engine checks the range.
    #[must_use]
    pub fn with_mask_threshold(mut self, value: f64) -> Self {
        self.mask_threshold = Some(value);
        self
    }

    /// Set the mask tolerance. The engine checks the range.
    #[must_use]
    pub fn with_mask_tolerance(mut self, value: f64) -> Self {
        self.mask_tolerance = Some(value);
        self
    }

    /// Set the keyword bias. The engine checks the range.
    #[must_use]
    pub fn with_keyword_bias(mut self, value: f64) -> Self {
        self.keyword_bias = Some(value);
        self
    }

    /// Set the maximum count of objects.
    #[must_use]
    pub fn with_max_objects(mut self, value: u32) -> Self {
        self.max_objects = Some(value);
        self
    }

    /// Set the maximum count of text lines.
    #[must_use]
    pub fn with_max_text_lines(mut self, value: u32) -> Self {
        self.max_text_lines = Some(value);
        self
    }

    /// Set the maximum count of tokens.
    #[must_use]
    pub fn with_max_tokens(mut self, value: u32) -> Self {
        self.max_tokens = Some(value);
        self
    }

    /// Turn non-maximum suppression on or off.
    #[must_use]
    pub fn with_nms(mut self, value: bool) -> Self {
        self.nms = Some(value);
        self
    }

    /// Turn class-agnostic non-maximum suppression on or off.
    #[must_use]
    pub fn with_agnostic_nms(mut self, value: bool) -> Self {
        self.agnostic_nms = Some(value);
        self
    }

    /// Set the mask format.
    #[must_use]
    pub fn with_mask_format(mut self, value: MaskFormat) -> Self {
        self.mask_format = Some(value);
        self
    }

    /// Set the language. It must be two lower-case letters, for example `en` or `pl`.
    pub fn with_language(mut self, language: &str) -> Result<Self, TaskError> {
        if !is_language_code(language) {
            return Err(TaskError::InvalidLanguage(language.to_owned()));
        }
        self.language = Some(language.to_owned());
        Ok(self)
    }

    /// Set the keywords.
    #[must_use]
    pub fn with_keywords<S: Into<String>>(mut self, keywords: impl IntoIterator<Item = S>) -> Self {
        self.keywords = Some(keywords.into_iter().map(Into::into).collect());
        self
    }

    /// Write the options as JSON. Settings that are not set are left out.
    pub fn to_json(&self) -> String {
        // Serialization of these plain types cannot fail, so the default is never used.
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Build = fn(TaskOptions) -> Result<TaskOptions, TaskError>;

    #[test]
    fn empty_options_write_an_empty_object() {
        assert_eq!(TaskOptions::new().to_json(), "{}");
    }

    #[test]
    fn presets_write_the_expected_json() {
        let cases = [
            (Preset::Fast, r#"{"sections":["scene"]}"#),
            (
                Preset::Objects,
                r#"{"sections":["objects"],"fields":["bbox","score"]}"#,
            ),
            (
                Preset::Full,
                concat!(
                    r#"{"sections":["scene","objects","regions","text","relations","events","reasoning"],"#,
                    r#""fields":["bbox","score","mask","point","position","description","count"],"#,
                    r#""mask_format":"polygons"}"#
                ),
            ),
        ];
        for (preset, expected) in cases {
            assert_eq!(
                TaskOptions::preset(preset).to_json(),
                expected,
                "{preset:?}"
            );
        }
    }

    #[test]
    fn every_setting_keeps_its_key_name() {
        let options = TaskOptions::new()
            .with_sections([Section::Regions])
            .with_fields([Field::Count])
            .with_conf(0.5)
            .and_then(|o| o.with_text_conf(0.25))
            .and_then(|o| o.with_iou(1.0))
            .and_then(|o| o.with_language("en"))
            .map(|o| {
                o.with_mask_threshold(0.5)
                    .with_mask_tolerance(2.0)
                    .with_keyword_bias(1.5)
                    .with_max_objects(10)
                    .with_max_text_lines(5)
                    .with_max_tokens(256)
                    .with_nms(true)
                    .with_agnostic_nms(false)
                    .with_mask_format(MaskFormat::Merged)
                    .with_keywords(["stop", "exit"])
            });
        let json: serde_json::Value = serde_json::from_str(&options.unwrap().to_json()).unwrap();
        let expected = serde_json::json!({
            "sections": ["regions"], "fields": ["count"], "conf": 0.5, "text_conf": 0.25,
            "iou": 1.0, "mask_threshold": 0.5, "mask_tolerance": 2.0, "keyword_bias": 1.5,
            "max_objects": 10, "max_text_lines": 5, "max_tokens": 256, "nms": true,
            "agnostic_nms": false, "mask_format": "merged", "language": "en",
            "keywords": ["stop", "exit"]
        });
        assert_eq!(json, expected);
    }

    #[test]
    fn mask_formats_use_lower_case_names() {
        let cases = [
            (MaskFormat::Largest, "largest"),
            (MaskFormat::Merged, "merged"),
            (MaskFormat::Polygons, "polygons"),
            (MaskFormat::Bitmap, "bitmap"),
        ];
        for (format, name) in cases {
            let json = TaskOptions::new().with_mask_format(format).to_json();
            assert_eq!(json, format!(r#"{{"mask_format":"{name}"}}"#));
        }
    }

    #[test]
    fn unit_range_settings_accept_the_edges() {
        let cases: [(f64, Build); 6] = [
            (0.0, |o| o.with_conf(0.0)),
            (1.0, |o| o.with_conf(1.0)),
            (0.0, |o| o.with_text_conf(0.0)),
            (1.0, |o| o.with_text_conf(1.0)),
            (0.0, |o| o.with_iou(0.0)),
            (1.0, |o| o.with_iou(1.0)),
        ];
        for (_, build) in cases {
            assert!(build(TaskOptions::new()).is_ok());
        }
    }

    #[test]
    fn unit_range_settings_reject_bad_values() {
        let cases: [(&str, Build); 6] = [
            ("conf", |o| o.with_conf(1.5)),
            ("conf", |o| o.with_conf(-0.1)),
            ("text_conf", |o| o.with_text_conf(2.0)),
            ("text_conf", |o| o.with_text_conf(f64::NAN)),
            ("iou", |o| o.with_iou(-1.0)),
            ("iou", |o| o.with_iou(f64::INFINITY)),
        ];
        for (name, build) in cases {
            let error = build(TaskOptions::new()).unwrap_err();
            assert!(matches!(error, TaskError::OutOfUnitRange { name: n, .. } if n == name));
        }
    }

    #[test]
    fn language_accepts_only_two_lower_case_letters() {
        for good in ["en", "pl", "zz"] {
            assert!(TaskOptions::new().with_language(good).is_ok(), "{good}");
        }
        for bad in ["", "e", "eng", "EN", "En", "e1", "é", "p ", "żż"] {
            let error = TaskOptions::new().with_language(bad).unwrap_err();
            assert_eq!(error, TaskError::InvalidLanguage(bad.to_owned()));
        }
    }

    #[test]
    fn error_messages_name_the_setting() {
        let error = TaskOptions::new().with_conf(2.0).unwrap_err();
        assert_eq!(
            error.to_string(),
            "setting `conf` must be in 0.0..=1.0, got 2"
        );
    }
}
