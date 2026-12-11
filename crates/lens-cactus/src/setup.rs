//! Pure helpers for the setup of the engine: the telemetry check and the engine file paths.

use std::path::PathBuf;

/// Error in the setup of the engine.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineSetupError {
    /// An environment variable does not have the value that keeps telemetry off.
    #[error("telemetry is not off: set {name}={expected} before the start")]
    TelemetryOn {
        /// Name of the variable.
        name: &'static str,
        /// The value that the variable must have.
        expected: &'static str,
    },
}

/// The variables that keep telemetry off, with the value that each one needs.
const TELEMETRY_OFF: [(&str, &str); 2] = [("CACTUS_TELEMETRY", "0"), ("DO_NOT_TRACK", "1")];

/// Check that `CACTUS_TELEMETRY` is `0` and `DO_NOT_TRACK` is `1`.
///
/// `lookup` reads one variable. The app does not set variables itself. `scripts/run.sh` does.
pub fn telemetry_is_off(lookup: impl Fn(&str) -> Option<String>) -> Result<(), EngineSetupError> {
    TELEMETRY_OFF.iter().try_for_each(|&(name, expected)| {
        (lookup(name).as_deref() == Some(expected))
            .then_some(())
            .ok_or(EngineSetupError::TelemetryOn { name, expected })
    })
}

/// Where the engine files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineFiles {
    /// Directory with `libcactus.a`. The linker reads it at build time. `None` means unset.
    pub lib_dir: Option<PathBuf>,
    /// Path of the weights file `mirage.cact`.
    pub weights: PathBuf,
}

/// A variable that is set and not empty.
fn non_empty(lookup: &impl Fn(&str) -> Option<String>, name: &str) -> Option<String> {
    lookup(name).filter(|value| !value.is_empty())
}

impl EngineFiles {
    /// Read `CACTUS_LIB_DIR` and `LENS_WEIGHTS`. An empty value counts as unset.
    ///
    /// `default_weights` is the path to use when `LENS_WEIGHTS` is unset. The caller makes it,
    /// for example `~/.cache/mirage-lens/mirage.cact`.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>, default_weights: PathBuf) -> Self {
        Self {
            lib_dir: non_empty(&lookup, "CACTUS_LIB_DIR").map(PathBuf::from),
            weights: non_empty(&lookup, "LENS_WEIGHTS").map_or(default_weights, PathBuf::from),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Pairs = &'static [(&'static str, &'static str)];

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| (*value).to_string())
        }
    }

    #[test]
    fn telemetry_check_table() {
        let cases: [(Pairs, Result<(), EngineSetupError>); 7] = [
            (&[("CACTUS_TELEMETRY", "0"), ("DO_NOT_TRACK", "1")], Ok(())),
            (&[], off("CACTUS_TELEMETRY", "0")),
            (&[("DO_NOT_TRACK", "1")], off("CACTUS_TELEMETRY", "0")),
            (&[("CACTUS_TELEMETRY", "0")], off("DO_NOT_TRACK", "1")),
            (
                &[("CACTUS_TELEMETRY", "1"), ("DO_NOT_TRACK", "1")],
                off("CACTUS_TELEMETRY", "0"),
            ),
            (
                &[("CACTUS_TELEMETRY", "0"), ("DO_NOT_TRACK", "0")],
                off("DO_NOT_TRACK", "1"),
            ),
            (
                &[("CACTUS_TELEMETRY", ""), ("DO_NOT_TRACK", "1")],
                off("CACTUS_TELEMETRY", "0"),
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(telemetry_is_off(env(pairs)), expected, "{pairs:?}");
        }
    }

    /// The expected error of a table row.
    fn off(name: &'static str, expected: &'static str) -> Result<(), EngineSetupError> {
        Err(EngineSetupError::TelemetryOn { name, expected })
    }

    #[test]
    fn telemetry_error_text_names_the_variable() {
        let error = EngineSetupError::TelemetryOn {
            name: "DO_NOT_TRACK",
            expected: "1",
        };
        assert_eq!(
            error.to_string(),
            "telemetry is not off: set DO_NOT_TRACK=1 before the start"
        );
    }

    #[test]
    fn engine_files_table() {
        let default = PathBuf::from("/cache/mirage.cact");
        let cases: [(Pairs, Option<&str>, &str); 5] = [
            (&[], None, "/cache/mirage.cact"),
            (
                &[("CACTUS_LIB_DIR", "/opt/engine")],
                Some("/opt/engine"),
                "/cache/mirage.cact",
            ),
            (&[("LENS_WEIGHTS", "/w/m.cact")], None, "/w/m.cact"),
            (
                &[("CACTUS_LIB_DIR", "/e"), ("LENS_WEIGHTS", "/w/m.cact")],
                Some("/e"),
                "/w/m.cact",
            ),
            (
                &[("CACTUS_LIB_DIR", ""), ("LENS_WEIGHTS", "")],
                None,
                "/cache/mirage.cact",
            ),
        ];
        for (pairs, lib_dir, weights) in cases {
            let files = EngineFiles::from_lookup(env(pairs), default.clone());
            assert_eq!(files.lib_dir, lib_dir.map(PathBuf::from), "{pairs:?}");
            assert_eq!(files.weights, PathBuf::from(weights), "{pairs:?}");
        }
    }
}
