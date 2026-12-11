//! The real Mirage engine behind `Inferer`. Every function here has CC 1.
//!
//! The engine fits each image onto its own 512-pixel canvas, so this adapter does not resize.
//! `cactus-rs` returns typed results. The adapter writes them back to the raw JSON that
//! `lens-core::parse` reads.

use cactus_rs::mirage::{
    Answers, DescribeOptions, Field, Form, Image, Language, MaskFormat, Mirage, Section, Weights,
};
use lens_core::task::TaskRequest;
use lens_pipeline::{Frame, InferError, Inferer};

use crate::answers::{answer_entry, form_json, pick_value};
use crate::dispatch::{Runner, dispatch};
use crate::form::{FormSink, apply_form};
use crate::options::{OptionSink, apply_options};
use crate::setup::{EngineFiles, telemetry_is_off};

/// Turn any displayable error into an engine error.
fn engine_error(error: impl std::fmt::Display) -> InferError {
    InferError::Engine(error.to_string())
}

/// Write the answers as raw form JSON.
fn answers_text(answers: &Answers) -> String {
    form_json(answers.iter().map(|(name, answer)| {
        let value = pick_value(
            answer.as_choice(),
            answer.as_count(),
            answer.as_text(),
            answer.as_bbox().map(<[u16; 4]>::from),
        );
        answer_entry(name, value, answer.probability(), answer.probabilities())
    }))
}

/// Mirage on the Cactus engine. Make it on the thread that runs the model.
#[derive(Debug)]
pub struct CactusInferer {
    mirage: Mirage,
}

impl CactusInferer {
    /// Check that telemetry is off, then load the weights into the engine.
    pub fn load(files: &EngineFiles) -> Result<Self, InferError> {
        telemetry_is_off(|name| std::env::var(name).ok())
            .map_err(engine_error)
            .and_then(|()| Weights::from_file(&files.weights).map_err(engine_error))
            .and_then(|weights| Mirage::builder(weights).build().map_err(engine_error))
            .map(|mirage| Self { mirage })
    }
}

impl Inferer for CactusInferer {
    fn infer(&mut self, frame: &Frame, request: &TaskRequest) -> Result<String, InferError> {
        Image::from_rgb(&frame.rgb, frame.width, frame.height)
            .map_err(engine_error)
            .and_then(|image| dispatch(self, &image, request))
    }
}

impl Runner for CactusInferer {
    type Image<'a> = Image<'a>;

    fn describe(&mut self, image: &Image<'_>, options_json: &str) -> Result<String, InferError> {
        apply_options(DescribeOptions::new(), options_json)
            .map_err(engine_error)
            .and_then(|options| {
                self.mirage
                    .describe_with_options(image, &options)
                    .map_err(engine_error)
            })
            .and_then(|description| serde_json::to_string(&description).map_err(engine_error))
    }

    fn extract(&mut self, image: &Image<'_>, form_json: &str) -> Result<String, InferError> {
        apply_form(Form::new(), form_json)
            .map_err(engine_error)
            .and_then(|form| self.mirage.extract(image, &form).map_err(engine_error))
            .map(|answers| answers_text(&answers))
    }
}

impl OptionSink for DescribeOptions {
    type Section = Section;
    type Field = Field;
    type MaskFormat = MaskFormat;
    type Language = Language;

    fn sections(self, value: Vec<Section>) -> Self {
        self.with_sections(value)
    }
    fn fields(self, value: Vec<Field>) -> Self {
        self.with_fields(value)
    }
    fn mask_format(self, value: MaskFormat) -> Self {
        self.with_mask_format(value)
    }
    fn conf(self, value: f32) -> Self {
        self.with_min_score(value)
    }
    fn text_conf(self, value: f32) -> Self {
        self.with_min_text_score(value)
    }
    fn iou(self, value: f32) -> Self {
        self.with_overlap(value)
    }
    fn mask_threshold(self, value: f32) -> Self {
        self.with_mask_threshold(value)
    }
    fn mask_tolerance(self, value: f32) -> Self {
        self.with_mask_tolerance(value)
    }
    fn keyword_bias(self, value: f32) -> Self {
        self.with_keyword_bias(value)
    }
    fn max_objects(self, value: u32) -> Self {
        self.with_max_objects(value)
    }
    fn max_text_lines(self, value: u32) -> Self {
        self.with_max_text_lines(value)
    }
    fn max_tokens(self, value: u32) -> Self {
        self.with_max_tokens(value)
    }
    fn nms(self, value: bool) -> Self {
        self.with_overlap_suppression(value)
    }
    fn agnostic_nms(self, value: bool) -> Self {
        self.with_suppression_across_names(value)
    }
    fn language(self, value: Language) -> Self {
        self.with_language(value)
    }
    fn keywords(self, value: Vec<String>) -> Self {
        self.with_keywords(value)
    }
}

impl FormSink for Form {
    fn choice(self, name: String, options: Vec<String>) -> Self {
        Form::choice(self, name, options)
    }
    fn count(self, name: String, min: u32, max: u32) -> Self {
        Form::count(self, name, min, max)
    }
    fn text(self, name: String, max_length: u32) -> Self {
        self.text_up_to(name, max_length)
    }
    fn bbox(self, name: String, of: String) -> Self {
        Form::bbox(self, name, of)
    }
}
