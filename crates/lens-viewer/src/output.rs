//! The one place where the program prints.

/// Print one line to the error stream.
#[allow(clippy::print_stderr)]
pub fn error_line(text: &str) {
    eprintln!("mirage-lens: {text}");
}

/// Print text to the output stream. The text has its own line ends.
#[allow(clippy::print_stdout)]
pub fn text_out(text: &str) {
    print!("{text}");
}
