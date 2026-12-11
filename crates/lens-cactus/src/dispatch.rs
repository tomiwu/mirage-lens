//! The choice between a description and a form. It is pure and has no engine type in it.

use lens_core::task::{Form, TaskRequest};
use lens_pipeline::InferError;

/// The two engine calls that a task can need. Each returns raw Mirage JSON.
pub trait Runner {
    /// The image type of the engine. It may borrow the pixels of a frame.
    type Image<'a>;

    /// Describe `image` with the options JSON.
    fn describe(
        &mut self,
        image: &Self::Image<'_>,
        options_json: &str,
    ) -> Result<String, InferError>;

    /// Fill the form JSON for `image`.
    fn extract(&mut self, image: &Self::Image<'_>, form_json: &str) -> Result<String, InferError>;
}

/// The form of a request, when it has fields. An empty form counts as no form.
fn active_form(request: &TaskRequest) -> Option<&Form> {
    request.form.as_ref().filter(|form| **form != Form::new())
}

/// Run the request on `runner`. A form wins over the options, as the engine ignores the options
/// on the form path.
pub fn dispatch<R: Runner>(
    runner: &mut R,
    image: &R::Image<'_>,
    request: &TaskRequest,
) -> Result<String, InferError> {
    match active_form(request) {
        Some(form) => runner.extract(image, &form.to_json()),
        None => runner.describe(image, &request.options.to_json()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lens_core::task::{Preset, TaskOptions};

    /// A runner that echoes the call.
    struct Echo;

    impl Runner for Echo {
        type Image<'a> = u8;

        fn describe(&mut self, image: &u8, options_json: &str) -> Result<String, InferError> {
            Ok(format!("describe {image} {options_json}"))
        }

        fn extract(&mut self, image: &u8, form_json: &str) -> Result<String, InferError> {
            Ok(format!("extract {image} {form_json}"))
        }
    }

    #[test]
    fn dispatch_table() {
        let options = TaskOptions::preset(Preset::Fast);
        let form = Form::new().choice("sign", ["stop"]);
        let cases = [
            (None, r#"describe 7 {"sections":["scene"]}"#),
            (Some(Form::new()), r#"describe 7 {"sections":["scene"]}"#),
            (Some(form), r#"extract 7 {"sign":{"enum":["stop"]}}"#),
        ];
        for (form, expected) in cases {
            let request = TaskRequest {
                options: options.clone(),
                form,
            };
            assert_eq!(dispatch(&mut Echo, &7, &request), Ok(expected.to_owned()));
        }
    }
}
