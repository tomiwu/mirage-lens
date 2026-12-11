//! The command line of mirage-lens: the argument model, the bench and the probe output.
//!
//! This crate holds the pure parts. `lens-viewer` calls it and does the I/O of the model and
//! the camera.

pub mod args;
pub mod bench;
pub mod command;
pub mod error;
pub mod frames;
pub mod probe;
pub mod report;
pub mod stats;

pub use args::{ArgsError, BenchArgs, Cli, Command, Format, PresetArg, config_path, parse_args};
pub use bench::{BenchPlan, run_bench};
pub use command::{
    bench_command, bench_or_fake, cpu_brand_text, fake_bench, plan_of, render, route,
};
pub use error::CliError;
pub use frames::load_frames;
pub use probe::render_probe;
pub use report::{BenchReport, HostInfo, render_json, render_table};
pub use stats::Stats;
