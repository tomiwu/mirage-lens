//! The `mirage-lens` binary. It calls `run` and nothing else.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    ExitCode::from(lens_viewer::main_status(&args))
}
