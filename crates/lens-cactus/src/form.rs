//! Pure translation of the form JSON into typed engine form fields.
//!
//! `TaskRequest` writes a form as `{"name": spec, ...}`. The engine API takes typed fields and
//! writes the `{"form": ...}` document itself. This module reads the JSON in field order and
//! calls one sink method per field. The sink is `cactus_rs::mirage::Form` in the engine build
//! and a fake in tests.

use std::fmt;

use serde::de::{Deserializer, MapAccess, Visitor};
use serde::{Deserialize, Serialize};

/// A receiver of typed form fields. Each method adds one field.
pub trait FormSink: Sized {
    /// Add a field with a fixed set of choices.
    fn choice(self, name: String, options: Vec<String>) -> Self;
    /// Add a field with a whole number from `min` to `max`.
    fn count(self, name: String, min: u32, max: u32) -> Self;
    /// Add a field with text of at most `max_length` characters.
    fn text(self, name: String, max_length: u32) -> Self;
    /// Add a field with the box of the earlier choice field `of`.
    fn bbox(self, name: String, of: String) -> Self;
}

/// The spec of one field. The keys are the ones that the engine reads.
#[derive(Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
enum Spec {
    Choice {
        #[serde(rename = "enum")]
        options: Vec<String>,
    },
    Bbox {
        #[serde(rename = "x-of")]
        of: String,
    },
    Plain(Plain),
}

/// A field with a number or text value.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
enum Plain {
    Count {
        minimum: u32,
        maximum: u32,
    },
    Text {
        #[serde(rename = "maxLength")]
        max_length: u32,
    },
}

/// The fields of a form in the order of the JSON text.
#[derive(Debug)]
struct Fields(Vec<(String, Spec)>);

struct FieldsVisitor;

impl<'de> Visitor<'de> for FieldsVisitor {
    type Value = Fields;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of form fields")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Fields, A::Error> {
        let mut fields = Vec::new();
        while let Some(entry) = map.next_entry()? {
            fields.push(entry);
        }
        Ok(Fields(fields))
    }
}

impl<'de> Deserialize<'de> for Fields {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(FieldsVisitor)
    }
}

/// Add one number or text field to `sink`.
fn apply_plain<K: FormSink>(sink: K, name: String, plain: Plain) -> K {
    match plain {
        Plain::Count { minimum, maximum } => sink.count(name, minimum, maximum),
        Plain::Text { max_length } => sink.text(name, max_length),
    }
}

/// Add one field to `sink`.
fn apply_field<K: FormSink>(sink: K, (name, spec): (String, Spec)) -> K {
    match spec {
        Spec::Choice { options } => sink.choice(name, options),
        Spec::Bbox { of } => sink.bbox(name, of),
        Spec::Plain(plain) => apply_plain(sink, name, plain),
    }
}

/// Read the form JSON and add each field to `sink`, in order.
///
/// Fails when the text is not a JSON object or a field has no known spec. A count with a
/// negative bound is such a spec, because the engine takes whole numbers from 0 up.
pub fn apply_form<K: FormSink>(sink: K, json: &str) -> Result<K, serde_json::Error> {
    let Fields(fields) = serde_json::from_str(json)?;
    Ok(fields.into_iter().fold(sink, apply_field))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::Form;

    /// A sink that writes each call as text.
    #[derive(Debug, Default)]
    struct Log(Vec<String>);

    impl Log {
        fn push(mut self, text: String) -> Self {
            self.0.push(text);
            self
        }
    }

    impl FormSink for Log {
        fn choice(self, name: String, options: Vec<String>) -> Self {
            self.push(format!("choice {name} {options:?}"))
        }
        fn count(self, name: String, min: u32, max: u32) -> Self {
            self.push(format!("count {name} {min} {max}"))
        }
        fn text(self, name: String, max_length: u32) -> Self {
            self.push(format!("text {name} {max_length}"))
        }
        fn bbox(self, name: String, of: String) -> Self {
            self.push(format!("bbox {name} {of}"))
        }
    }

    fn calls(json: &str) -> Vec<String> {
        apply_form(Log::default(), json)
            .map(|log| log.0)
            .unwrap_or_default()
    }

    #[test]
    fn empty_object_adds_nothing() {
        assert_eq!(calls("{}"), Vec::<String>::new());
    }

    #[test]
    fn form_of_task_request_keeps_field_order() -> Result<(), lens_core::task::TaskError> {
        let form = Form::new()
            .choice("sign", ["stop", "yield"])
            .bbox("where", "sign")?
            .count("cars", 0, 5)?
            .text("words", 20);
        assert_eq!(
            calls(&form.to_json()),
            [
                r#"choice sign ["stop", "yield"]"#,
                "bbox where sign",
                "count cars 0 5",
                "text words 20",
            ]
        );
        Ok(())
    }

    #[test]
    fn bad_forms_are_errors() {
        let cases = [
            "",
            "[]",
            r#"{"a":1}"#,
            r#"{"a":{"type":"integer","minimum":-1,"maximum":2}}"#,
            r#"{"a":{"type":"boolean"}}"#,
        ];
        for json in cases {
            assert!(apply_form(Log::default(), json).is_err(), "{json}");
        }
    }

    #[test]
    fn spec_round_trips_through_serde() -> Result<(), serde_json::Error> {
        let spec = Spec::Plain(Plain::Count {
            minimum: 1,
            maximum: 2,
        });
        let json = serde_json::to_string(&spec)?;
        assert_eq!(serde_json::from_str::<Spec>(&json)?, spec);
        let fields: Result<Fields, _> = serde_json::from_str("7");
        assert_eq!(
            fields
                .map_err(|e| e.to_string())
                .err()
                .map(|e| e.contains("a map")),
            Some(true)
        );
        Ok(())
    }
}
