//! The one place where the program prints.

/// Print one line to the error stream.
#[allow(clippy::print_stderr)]
pub fn error_line(text: &str) {
    eprintln!("mirage-lens: {text}");
}
