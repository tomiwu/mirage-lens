//! The engine factory. The real engine needs the `engine` feature.

use std::path::PathBuf;

/// The weights path when `LENS_WEIGHTS` is unset: `<home>/.cache/mirage-lens/engine/mirage.cact`.
pub fn default_weights(home: Option<String>) -> PathBuf {
    PathBuf::from(home.unwrap_or_default()).join(".cache/mirage-lens/engine/mirage.cact")
}

/// The text of the telemetry error, when the check is on and it fails.
///
/// `lookup` reads one environment variable.
pub fn telemetry_error(enabled: bool, lookup: impl Fn(&str) -> Option<String>) -> Option<String> {
    enabled
        .then(|| lens_cactus::telemetry_is_off(lookup))
        .and_then(Result::err)
        .map(|error| error.to_string())
}

/// The factory of the real engine. The worker thread calls it.
#[cfg(feature = "engine")]
pub fn factory() -> Result<
    impl FnOnce() -> Result<lens_cactus::CactusInferer, lens_pipeline::InferError> + Send + 'static,
    crate::error::ViewerError,
> {
    let files = lens_cactus::EngineFiles::from_lookup(
        |name| std::env::var(name).ok(),
        default_weights(std::env::var("HOME").ok()),
    );
    Ok(move || lens_cactus::CactusInferer::load(&files))
}

/// Without the `engine` feature there is no engine.
#[cfg(not(feature = "engine"))]
pub fn factory() -> Result<
    fn() -> Result<crate::pipeline::NoInferer, lens_pipeline::InferError>,
    crate::error::ViewerError,
> {
    Err(crate::error::ViewerError::NoEngine)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(telemetry: &str, track: &str) -> impl Fn(&str) -> Option<String> {
        let telemetry = telemetry.to_owned();
        let track = track.to_owned();
        move |name| match name {
            "CACTUS_TELEMETRY" => Some(telemetry.clone()),
            "DO_NOT_TRACK" => Some(track.clone()),
            _ => None,
        }
    }

    #[test]
    fn default_weights_sit_in_the_cache_of_the_home_directory() {
        assert_eq!(
            default_weights(Some("/home/u".to_owned())),
            PathBuf::from("/home/u/.cache/mirage-lens/engine/mirage.cact")
        );
        assert_eq!(
            default_weights(None),
            PathBuf::from(".cache/mirage-lens/engine/mirage.cact")
        );
    }

    #[test]
    fn telemetry_error_reports_only_when_the_check_is_on_and_fails() {
        assert_eq!(telemetry_error(true, lookup("0", "1")), None);
        assert_eq!(telemetry_error(false, lookup("1", "0")), None);
        let text = telemetry_error(true, lookup("1", "1")).unwrap();
        assert!(text.contains("CACTUS_TELEMETRY=0"), "{text}");
    }
}
