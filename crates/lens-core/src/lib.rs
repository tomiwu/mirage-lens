//! Pure types and logic of mirage-lens.
//!
//! This crate has no threads and no platform code. The only I/O is `config::Config::load`. It builds and tests on Linux and macOS.

pub mod config;
pub mod output;
pub mod overlay;
pub mod parse;
pub mod task;

/// Name of this crate. The scaffold uses it to prove that the toolchain and the gates run.
pub const CRATE_NAME: &str = "lens-core";

/// Return the name of this crate.
pub fn crate_name() -> &'static str {
    CRATE_NAME
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crate_name_is_lens_core() {
        assert_eq!(crate_name(), "lens-core");
    }
}
