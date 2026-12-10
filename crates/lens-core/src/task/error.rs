//! Errors of the task builders.

/// A task builder got a value that the engine cannot use.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TaskError {
    /// A setting must be in 0.0..=1.0.
    #[error("setting `{name}` must be in 0.0..=1.0, got {value}")]
    OutOfUnitRange {
        /// Name of the setting.
        name: &'static str,
        /// The rejected value.
        value: f64,
    },
    /// The language must be two lower-case ASCII letters.
    #[error("language must be two lower-case letters, got `{0}`")]
    InvalidLanguage(String),
    /// A `bbox` form field must name an earlier `choice` field.
    #[error("form field `{field}` needs an earlier choice field named `{source_field}`")]
    UnknownBboxSource {
        /// Name of the `bbox` field.
        field: String,
        /// Name that is not an earlier `choice` field.
        source_field: String,
    },
    /// The minimum of a `count` field is above its maximum.
    #[error("form field `{field}` has minimum {min} above maximum {max}")]
    InvalidCountRange {
        /// Name of the `count` field.
        field: String,
        /// The minimum.
        min: i64,
        /// The maximum.
        max: i64,
    },
}
