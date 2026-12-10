//! Typed choice of Mirage tasks.
//!
//! Mirage has no free text prompt. The engine reads an options JSON and an optional form JSON.
//! This module builds both from typed values.

mod error;
mod form;
mod options;

pub use error::TaskError;
pub use form::Form;
pub use options::{Field, MaskFormat, Preset, Section, TaskOptions};

/// A full task: the options and an optional form.
///
/// A request with a form and no sections is allowed. The form is the fast path.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TaskRequest {
    /// Options of the task.
    pub options: TaskOptions,
    /// Structured form to fill, if any.
    pub form: Option<Form>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_request_has_no_options_and_no_form() {
        let request = TaskRequest::default();
        assert_eq!(request.options.to_json(), "{}");
        assert!(request.form.is_none());
    }

    #[test]
    fn request_with_form_and_no_sections_is_allowed() {
        let form = Form::new().choice("sign", ["stop", "yield"]);
        let request = TaskRequest {
            options: TaskOptions::new(),
            form: Some(form),
        };
        assert_eq!(request.options.to_json(), "{}");
        assert!(request.form.is_some());
    }
}
