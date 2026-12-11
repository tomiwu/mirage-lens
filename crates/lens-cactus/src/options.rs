//! Pure translation of the task options JSON into typed engine settings.
//!
//! `cactus-rs` has no entry point for raw options JSON. It takes typed settings. This module
//! reads the JSON of `TaskOptions::to_json()` and calls one sink method per setting that is set.
//! The sink is `cactus_rs::mirage::DescribeOptions` in the engine build and a fake in tests.
//! Every key of the JSON has the same name in the engine. `language` and `keywords` go to
//! separate arguments of the engine call. The sink hides that.

use serde::Deserialize;
use serde::de::DeserializeOwned;

/// A receiver of typed engine settings. Each method sets one setting.
pub trait OptionSink: Sized {
    /// Type of a section name.
    type Section: DeserializeOwned;
    /// Type of a field name.
    type Field: DeserializeOwned;
    /// Type of a mask format.
    type MaskFormat: DeserializeOwned;
    /// Type of a language code.
    type Language: DeserializeOwned;

    /// Set the sections.
    fn sections(self, value: Vec<Self::Section>) -> Self;
    /// Set the fields.
    fn fields(self, value: Vec<Self::Field>) -> Self;
    /// Set the mask format.
    fn mask_format(self, value: Self::MaskFormat) -> Self;
    /// Set `conf`.
    fn conf(self, value: f32) -> Self;
    /// Set `text_conf`.
    fn text_conf(self, value: f32) -> Self;
    /// Set `iou`.
    fn iou(self, value: f32) -> Self;
    /// Set `mask_threshold`.
    fn mask_threshold(self, value: f32) -> Self;
    /// Set `mask_tolerance`.
    fn mask_tolerance(self, value: f32) -> Self;
    /// Set `keyword_bias`.
    fn keyword_bias(self, value: f32) -> Self;
    /// Set `max_objects`.
    fn max_objects(self, value: u32) -> Self;
    /// Set `max_text_lines`.
    fn max_text_lines(self, value: u32) -> Self;
    /// Set `max_tokens`.
    fn max_tokens(self, value: u32) -> Self;
    /// Set `nms`.
    fn nms(self, value: bool) -> Self;
    /// Set `agnostic_nms`.
    fn agnostic_nms(self, value: bool) -> Self;
    /// Set the language of names and descriptions.
    fn language(self, value: Self::Language) -> Self;
    /// Set the keywords.
    fn keywords(self, value: Vec<String>) -> Self;
}

/// The settings of the options JSON. A key that is absent stays `None`. Unknown keys are ignored.
#[derive(Debug, Deserialize)]
#[serde(bound = "")]
struct Settings<K: OptionSink> {
    sections: Option<Vec<K::Section>>,
    fields: Option<Vec<K::Field>>,
    mask_format: Option<K::MaskFormat>,
    conf: Option<f32>,
    text_conf: Option<f32>,
    iou: Option<f32>,
    mask_threshold: Option<f32>,
    mask_tolerance: Option<f32>,
    keyword_bias: Option<f32>,
    max_objects: Option<u32>,
    max_text_lines: Option<u32>,
    max_tokens: Option<u32>,
    nms: Option<bool>,
    agnostic_nms: Option<bool>,
    language: Option<K::Language>,
    keywords: Option<Vec<String>>,
}

/// Apply `set` to `sink` when `value` is present.
fn apply<K, T>(sink: K, value: Option<T>, set: impl FnOnce(K, T) -> K) -> K {
    match value {
        Some(value) => set(sink, value),
        None => sink,
    }
}

/// Read the options JSON and set each setting that it holds on `sink`.
///
/// Fails when the text is not a JSON object or a value has the wrong type or is not known to
/// the engine, for example a language that the engine does not support.
pub fn apply_options<K: OptionSink>(sink: K, json: &str) -> Result<K, serde_json::Error> {
    let s: Settings<K> = serde_json::from_str(json)?;
    let sink = apply(sink, s.sections, K::sections);
    let sink = apply(sink, s.fields, K::fields);
    let sink = apply(sink, s.mask_format, K::mask_format);
    let sink = apply(sink, s.conf, K::conf);
    let sink = apply(sink, s.text_conf, K::text_conf);
    let sink = apply(sink, s.iou, K::iou);
    let sink = apply(sink, s.mask_threshold, K::mask_threshold);
    let sink = apply(sink, s.mask_tolerance, K::mask_tolerance);
    let sink = apply(sink, s.keyword_bias, K::keyword_bias);
    let sink = apply(sink, s.max_objects, K::max_objects);
    let sink = apply(sink, s.max_text_lines, K::max_text_lines);
    let sink = apply(sink, s.max_tokens, K::max_tokens);
    let sink = apply(sink, s.nms, K::nms);
    let sink = apply(sink, s.agnostic_nms, K::agnostic_nms);
    let sink = apply(sink, s.language, K::language);
    Ok(apply(sink, s.keywords, K::keywords))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::{Field, MaskFormat, Preset, Section, TaskOptions};

    /// A sink that writes each call as `name=value` text.
    #[derive(Debug, Default)]
    struct Log(Vec<String>);

    impl Log {
        fn push(mut self, text: String) -> Self {
            self.0.push(text);
            self
        }
    }

    impl OptionSink for Log {
        type Section = String;
        type Field = String;
        type MaskFormat = String;
        type Language = String;

        fn sections(self, v: Vec<String>) -> Self {
            self.push(format!("sections={v:?}"))
        }
        fn fields(self, v: Vec<String>) -> Self {
            self.push(format!("fields={v:?}"))
        }
        fn mask_format(self, v: String) -> Self {
            self.push(format!("mask_format={v}"))
        }
        fn conf(self, v: f32) -> Self {
            self.push(format!("conf={v}"))
        }
        fn text_conf(self, v: f32) -> Self {
            self.push(format!("text_conf={v}"))
        }
        fn iou(self, v: f32) -> Self {
            self.push(format!("iou={v}"))
        }
        fn mask_threshold(self, v: f32) -> Self {
            self.push(format!("mask_threshold={v}"))
        }
        fn mask_tolerance(self, v: f32) -> Self {
            self.push(format!("mask_tolerance={v}"))
        }
        fn keyword_bias(self, v: f32) -> Self {
            self.push(format!("keyword_bias={v}"))
        }
        fn max_objects(self, v: u32) -> Self {
            self.push(format!("max_objects={v}"))
        }
        fn max_text_lines(self, v: u32) -> Self {
            self.push(format!("max_text_lines={v}"))
        }
        fn max_tokens(self, v: u32) -> Self {
            self.push(format!("max_tokens={v}"))
        }
        fn nms(self, v: bool) -> Self {
            self.push(format!("nms={v}"))
        }
        fn agnostic_nms(self, v: bool) -> Self {
            self.push(format!("agnostic_nms={v}"))
        }
        fn language(self, v: String) -> Self {
            self.push(format!("language={v}"))
        }
        fn keywords(self, v: Vec<String>) -> Self {
            self.push(format!("keywords={v:?}"))
        }
    }

    fn calls(json: &str) -> Vec<String> {
        apply_options(Log::default(), json)
            .map(|log| log.0)
            .unwrap_or_default()
    }

    #[test]
    fn empty_object_sets_nothing() {
        assert_eq!(calls("{}"), Vec::<String>::new());
    }

    #[test]
    fn every_key_reaches_its_sink_method() {
        let json = r#"{"sections":["scene"],"fields":["bbox"],"mask_format":"bitmap",
            "conf":0.5,"text_conf":0.25,"iou":0.75,"mask_threshold":0.5,"mask_tolerance":2.0,
            "keyword_bias":10.0,"max_objects":3,"max_text_lines":4,"max_tokens":5,
            "nms":true,"agnostic_nms":false,"language":"de","keywords":["pallet"],"other":1}"#;
        assert_eq!(
            calls(json),
            [
                r#"sections=["scene"]"#,
                r#"fields=["bbox"]"#,
                "mask_format=bitmap",
                "conf=0.5",
                "text_conf=0.25",
                "iou=0.75",
                "mask_threshold=0.5",
                "mask_tolerance=2",
                "keyword_bias=10",
                "max_objects=3",
                "max_text_lines=4",
                "max_tokens=5",
                "nms=true",
                "agnostic_nms=false",
                "language=de",
                r#"keywords=["pallet"]"#,
            ]
        );
    }

    #[test]
    fn bad_json_and_bad_types_are_errors() {
        for json in ["", "[]", r#"{"conf":"high"}"#, r#"{"max_objects":-1}"#] {
            assert!(apply_options(Log::default(), json).is_err(), "{json}");
        }
    }

    #[test]
    fn json_of_task_options_is_accepted() -> Result<(), lens_core::task::TaskError> {
        let options = TaskOptions::preset(Preset::Full)
            .with_conf(0.4)?
            .with_language("fr")?
            .with_keywords(["door"]);
        let log = calls(&options.to_json());
        assert_eq!(log.len(), 6);
        assert_eq!(log[0].matches('"').count(), 2 * Section::ALL.len());
        assert_eq!(log[1].matches('"').count(), 2 * Field::ALL.len());
        assert_eq!(log[2], "mask_format=polygons");
        assert_eq!(log[3], "conf=0.4");
        assert_eq!(log[4], "language=fr");
        assert_eq!(log[5], r#"keywords=["door"]"#);
        let _ = MaskFormat::Bitmap;
        Ok(())
    }
}
