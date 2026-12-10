//! The text of the status bar.

/// Text that the status bar shows before the first result.
pub const WAITING: &str = "waiting for the first result";

/// Build the status line.
///
/// An error replaces everything else. With no result yet, the line says so. An unknown
/// inference time or frame rate is left out.
pub fn status_line(
    age_ms: Option<u64>,
    inference_ms: Option<u64>,
    dropped: u64,
    fps: Option<f32>,
    error: Option<&str>,
) -> String {
    if let Some(text) = error {
        return format!("error: {text}");
    }
    let Some(age) = age_ms else {
        return WAITING.to_owned();
    };
    let parts = [
        Some(format!("result age {age} ms")),
        inference_ms.map(|ms| format!("inference {ms} ms")),
        Some(format!("dropped {dropped}")),
        fps.map(|value| format!("video {value:.1} fps")),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" | ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_covers_each_state() {
        let cases = [
            (
                (Some(340), Some(182), 41, Some(25.0), None),
                "result age 340 ms | inference 182 ms | dropped 41 | video 25.0 fps",
            ),
            (
                (Some(340), None, 0, None, None),
                "result age 340 ms | dropped 0",
            ),
            (
                (Some(5), Some(9), 2, None, None),
                "result age 5 ms | inference 9 ms | dropped 2",
            ),
            ((None, None, 7, Some(25.0), None), WAITING),
            (
                (Some(340), Some(182), 41, Some(25.0), Some("engine failed")),
                "error: engine failed",
            ),
            ((None, None, 0, None, Some("no result")), "error: no result"),
        ];
        for ((age, inference, dropped, fps, error), expected) in cases {
            assert_eq!(status_line(age, inference, dropped, fps, error), expected);
        }
    }
}
