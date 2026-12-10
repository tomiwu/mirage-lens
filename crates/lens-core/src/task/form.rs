//! Form builder. A form asks Mirage for a structured answer.

use serde::{Serialize, Serializer};

use super::TaskError;

/// The kind of one form field. It writes the JSON shape that the engine reads.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
enum FieldSpec {
    Choice {
        #[serde(rename = "enum")]
        options: Vec<String>,
    },
    Bbox {
        #[serde(rename = "x-source")]
        source: &'static str,
        #[serde(rename = "x-of")]
        of: String,
    },
    Count {
        #[serde(rename = "type")]
        kind: &'static str,
        minimum: i64,
        maximum: i64,
    },
    Text {
        #[serde(rename = "type")]
        kind: &'static str,
        #[serde(rename = "maxLength")]
        max_length: u32,
    },
}

/// A form of named fields. The order of the fields is kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Form {
    fields: Vec<(String, FieldSpec)>,
}

impl Serialize for Form {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.fields.iter().map(|(name, spec)| (name, spec)))
    }
}

impl Form {
    /// Make an empty form.
    pub fn new() -> Self {
        Self::default()
    }

    fn with_field(mut self, name: &str, spec: FieldSpec) -> Self {
        self.fields.push((name.to_owned(), spec));
        self
    }

    fn has_choice(&self, name: &str) -> bool {
        self.fields
            .iter()
            .any(|(n, spec)| n == name && matches!(spec, FieldSpec::Choice { .. }))
    }

    /// Add a field that picks one of the given values.
    #[must_use]
    pub fn choice<S: Into<String>>(self, name: &str, options: impl IntoIterator<Item = S>) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        self.with_field(name, FieldSpec::Choice { options })
    }

    /// Add an integer field from `min` to `max`. `min` must not be above `max`.
    pub fn count(self, name: &str, min: i64, max: i64) -> Result<Self, TaskError> {
        if min > max {
            return Err(TaskError::InvalidCountRange {
                field: name.to_owned(),
                min,
                max,
            });
        }
        Ok(self.with_field(
            name,
            FieldSpec::Count {
                kind: "integer",
                minimum: min,
                maximum: max,
            },
        ))
    }

    /// Add a text field with a maximum length.
    #[must_use]
    pub fn text(self, name: &str, max_length: u32) -> Self {
        self.with_field(
            name,
            FieldSpec::Text {
                kind: "string",
                max_length,
            },
        )
    }

    /// Add a field that gives the box of an earlier `choice` field named `of`.
    pub fn bbox(self, name: &str, of: &str) -> Result<Self, TaskError> {
        if !self.has_choice(of) {
            return Err(TaskError::UnknownBboxSource {
                field: name.to_owned(),
                source_field: of.to_owned(),
            });
        }
        Ok(self.with_field(
            name,
            FieldSpec::Bbox {
                source: "bbox",
                of: of.to_owned(),
            },
        ))
    }

    /// Write the form as JSON. The fields keep the order in which they were added.
    pub fn to_json(&self) -> String {
        // Serialization of these plain types cannot fail, so the default is never used.
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_form_writes_an_empty_object() {
        assert_eq!(Form::new().to_json(), "{}");
    }

    #[test]
    fn form_keeps_field_order_and_shape() -> Result<(), TaskError> {
        let form = Form::new()
            .choice("sign", ["stop", "yield"])
            .bbox("where", "sign")?
            .count("cars", 0, 5)?
            .text("words", 20);
        let expected = concat!(
            r#"{"sign":{"enum":["stop","yield"]},"#,
            r#""where":{"x-source":"bbox","x-of":"sign"},"#,
            r#""cars":{"type":"integer","minimum":0,"maximum":5},"#,
            r#""words":{"type":"string","maxLength":20}}"#
        );
        assert_eq!(form.to_json(), expected);
        Ok(())
    }

    #[test]
    fn count_accepts_equal_bounds() -> Result<(), TaskError> {
        let form = Form::new().count("n", 3, 3)?;
        assert_eq!(
            form.to_json(),
            r#"{"n":{"type":"integer","minimum":3,"maximum":3}}"#
        );
        Ok(())
    }

    #[test]
    fn count_rejects_min_above_max() {
        let error = Form::new().count("n", 6, 5).unwrap_err();
        assert_eq!(
            error,
            TaskError::InvalidCountRange {
                field: "n".into(),
                min: 6,
                max: 5
            }
        );
    }

    #[test]
    fn bbox_needs_an_earlier_choice() {
        let unknown = Form::new().bbox("where", "sign").unwrap_err();
        let wrong_kind = Form::new()
            .text("sign", 5)
            .bbox("where", "sign")
            .unwrap_err();
        let expected = TaskError::UnknownBboxSource {
            field: "where".into(),
            source_field: "sign".into(),
        };
        assert_eq!(unknown, expected);
        assert_eq!(wrong_kind, expected);
    }

    #[test]
    fn bbox_may_follow_a_choice_with_other_fields_between() {
        let form = Form::new().choice("a", ["x"]).text("t", 1).bbox("b", "a");
        assert!(form.is_ok());
    }
}
