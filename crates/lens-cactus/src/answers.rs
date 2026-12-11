//! Pure rebuild of the raw form answer JSON from the typed answers of the engine API.
//!
//! The engine API returns typed answers. The pipeline needs the raw JSON, which
//! `lens-core::parse` reads. An answer with no value is left out, so the parser does not fail.

use serde_json::{Map, Value, json};

/// Pick the one value that an answer has, as JSON. `None` when the answer has no value.
pub fn pick_value(
    choice: Option<&str>,
    count: Option<i64>,
    text: Option<&str>,
    bbox: Option<[u16; 4]>,
) -> Option<Value> {
    choice
        .map(Value::from)
        .or(count.map(Value::from))
        .or(text.map(Value::from))
        .or(bbox.map(Value::from))
}

/// Write the answer of one field. `None` when the answer has no value.
///
/// The `probability` key is left out when unset. The `probabilities` key is left out when empty.
pub fn answer_entry(
    name: &str,
    value: Option<Value>,
    probability: Option<f64>,
    probabilities: &[(String, f64)],
) -> Option<(String, Value)> {
    let mut answer = Map::new();
    answer.insert("value".to_owned(), value?);
    answer.extend(probability.map(|p| ("probability".to_owned(), json!(p))));
    answer.extend((!probabilities.is_empty()).then(|| {
        let table = probabilities.iter().map(|(k, p)| (k.clone(), json!(p)));
        ("probabilities".to_owned(), Value::Object(table.collect()))
    }));
    Some((name.to_owned(), Value::Object(answer)))
}

/// Write the answers as the document `{"form": {...}}`. Entries that are `None` are skipped.
pub fn form_json(entries: impl IntoIterator<Item = Option<(String, Value)>>) -> String {
    let answers: Map<String, Value> = entries.into_iter().flatten().collect();
    json!({ "form": answers }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::output::AnswerValue;
    use lens_core::parse::parse_output;

    #[test]
    fn pick_value_table() {
        let cases = [
            (
                pick_value(Some("stop"), None, None, None),
                Some(json!("stop")),
            ),
            (pick_value(None, Some(3), None, None), Some(json!(3))),
            (
                pick_value(None, None, Some("exit"), None),
                Some(json!("exit")),
            ),
            (
                pick_value(None, None, None, Some([1, 2, 3, 4])),
                Some(json!([1, 2, 3, 4])),
            ),
            (pick_value(None, None, None, None), None),
        ];
        for (actual, expected) in cases {
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn answer_without_value_is_left_out() {
        assert_eq!(answer_entry("a", None, Some(0.5), &[]), None);
    }

    #[test]
    fn answer_entry_keeps_only_the_keys_that_are_set() {
        let table = [("stop".to_owned(), 0.75), ("-".to_owned(), 0.25)];
        let cases = [
            (
                Some(0.5),
                &table[..],
                json!({"value":"v","probability":0.5,"probabilities":{"stop":0.75,"-":0.25}}),
            ),
            (
                None,
                &table[..],
                json!({"value":"v","probabilities":{"stop":0.75,"-":0.25}}),
            ),
            (Some(0.5), &[][..], json!({"value":"v","probability":0.5})),
            (None, &[][..], json!({"value":"v"})),
        ];
        for (probability, probabilities, expected) in cases {
            let entry = answer_entry("f", Some(json!("v")), probability, probabilities);
            assert_eq!(entry, Some(("f".to_owned(), expected)));
        }
    }

    #[test]
    fn form_json_is_read_by_the_core_parser() {
        let table = [("stop".to_owned(), 0.75), ("-".to_owned(), 0.25)];
        let text = form_json([
            answer_entry("sign", Some(json!("stop")), None, &table),
            answer_entry("none", None, None, &[]),
            answer_entry("where", Some(json!([1, 2, 3, 4])), Some(0.5), &[]),
        ]);
        let output = parse_output(&text);
        let form = output.map(|o| o.form).unwrap_or_default();
        assert_eq!(form.len(), 2);
        assert_eq!(
            form.get("sign").map(|a| &a.value),
            Some(&AnswerValue::Label("stop".to_owned()))
        );
        assert_eq!(form.get("sign").map(|a| a.probabilities.len()), Some(2));
        assert_eq!(form.get("where").and_then(|a| a.probability), Some(0.5));
    }

    #[test]
    fn no_answers_write_an_empty_form() {
        assert_eq!(form_json([]), r#"{"form":{}}"#);
    }
}
