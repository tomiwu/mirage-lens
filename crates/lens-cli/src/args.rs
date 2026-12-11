//! The argument model of the `mirage-lens` command.

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand, ValueEnum};
use lens_core::task::Preset;

/// The error of the argument parser. It also stands for `--help` and `--version`.
pub use clap::Error as ArgsError;

/// The config path when neither the flag nor `LENS_CONFIG` names one.
pub const DEFAULT_CONFIG: &str = "./lens.local.toml";

/// The command line. No subcommand means the viewer.
#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(
    name = "mirage-lens",
    version,
    about = "Live viewer for the Mirage vision model"
)]
pub struct Cli {
    /// Path of the config file. The default is `LENS_CONFIG`, then `./lens.local.toml`.
    #[arg(long, global = true, value_name = "FILE")]
    pub config: Option<PathBuf>,
    /// Show a built-in demo instead of the camera.
    #[arg(long, global = true)]
    pub demo: bool,
    /// The subcommand, if any.
    #[command(subcommand)]
    pub command: Option<Command>,
}

/// The subcommands.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Measure the model speed on image files.
    Bench(BenchArgs),
    /// Print the codec and the size of the camera stream.
    ProbeRtsp,
}

/// The arguments of `bench`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct BenchArgs {
    /// Folder with PNG and JPEG files.
    #[arg(long, value_name = "DIR")]
    pub images: PathBuf,
    /// The task preset.
    #[arg(long, value_enum)]
    pub preset: PresetArg,
    /// Number of timed passes over all images.
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
    pub runs: u32,
    /// Number of passes before the timed passes. They are not counted.
    #[arg(long, default_value_t = 0)]
    pub warmup: u32,
    /// Repeat the passes until this many seconds are over. It shows thermal throttle.
    #[arg(long, value_name = "S", value_parser = clap::value_parser!(u64).range(1..))]
    pub duration_secs: Option<u64>,
    /// The output format.
    #[arg(long, value_enum, default_value_t = Format::Table)]
    pub format: Format,
    /// Use a fake model. It needs no engine and no weights.
    #[arg(long)]
    pub fake: bool,
}

/// The output format of `bench`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    /// One JSON document.
    Json,
    /// A plain text table.
    Table,
}

/// The preset names that the command line accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PresetArg {
    /// Section `scene` only.
    Fast,
    /// Objects with boxes and scores.
    Objects,
    /// All sections and all fields.
    Full,
}

impl PresetArg {
    /// The preset of the task model.
    pub fn preset(self) -> Preset {
        match self {
            Self::Fast => Preset::Fast,
            Self::Objects => Preset::Objects,
            Self::Full => Preset::Full,
        }
    }

    /// The name that the user typed.
    pub fn name(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Objects => "objects",
            Self::Full => "full",
        }
    }
}

/// Read the command line. `args` has no program name.
pub fn parse_args(args: &[String]) -> Result<Cli, ArgsError> {
    Cli::try_parse_from(std::iter::once("mirage-lens").chain(args.iter().map(String::as_str)))
}

/// Pick the config path in order: the flag, `env_config` (the value of `LENS_CONFIG`), the
/// default. An empty `env_config` counts as unset.
pub fn config_path(flag: Option<&Path>, env_config: Option<String>) -> PathBuf {
    flag.map(Path::to_path_buf)
        .or_else(|| {
            env_config
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CONFIG))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    fn parse(line: &str) -> Result<Cli, ArgsError> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse_args(&args)
    }

    fn bench(cli: &Cli) -> &BenchArgs {
        match &cli.command {
            Some(Command::Bench(args)) => args,
            other => panic!("not a bench command: {other:?}"),
        }
    }

    #[test]
    fn no_subcommand_means_the_viewer() {
        let cli = parse("").unwrap();
        assert_eq!((cli.command, cli.config, cli.demo), (None, None, false));
    }

    #[test]
    fn global_flags_work_before_and_after_the_subcommand() {
        let cli = parse("--demo --config a.toml").unwrap();
        assert_eq!((cli.demo, cli.config), (true, Some("a.toml".into())));
        let cli = parse("probe-rtsp --config b.toml").unwrap();
        assert_eq!(cli.command, Some(Command::ProbeRtsp));
        assert_eq!(cli.config, Some("b.toml".into()));
    }

    #[test]
    fn bench_has_defaults_for_the_optional_flags() {
        let cli = parse("bench --images pics --preset fast --runs 3").unwrap();
        let args = bench(&cli);
        assert_eq!(args.images, PathBuf::from("pics"));
        assert_eq!(
            (args.preset, args.runs, args.warmup),
            (PresetArg::Fast, 3, 0)
        );
        assert_eq!(
            (args.duration_secs, args.format, args.fake),
            (None, Format::Table, false)
        );
    }

    #[test]
    fn bench_reads_every_flag() {
        let cli = parse(
            "bench --images d --preset full --runs 2 --warmup 1 --duration-secs 60 \
             --format json --fake",
        )
        .unwrap();
        let args = bench(&cli);
        assert_eq!(
            (args.preset, args.runs, args.warmup),
            (PresetArg::Full, 2, 1)
        );
        assert_eq!(
            (args.duration_secs, args.format, args.fake),
            (Some(60), Format::Json, true)
        );
    }

    #[test]
    fn bad_command_lines_are_rejected() {
        let cases = [
            (
                "bench --preset fast --runs 1",
                ErrorKind::MissingRequiredArgument,
            ),
            (
                "bench --images d --runs 1",
                ErrorKind::MissingRequiredArgument,
            ),
            (
                "bench --images d --preset fast",
                ErrorKind::MissingRequiredArgument,
            ),
            (
                "bench --images d --preset huge --runs 1",
                ErrorKind::InvalidValue,
            ),
            (
                "bench --images d --preset fast --runs 0",
                ErrorKind::ValueValidation,
            ),
            (
                "bench --images d --preset fast --runs x",
                ErrorKind::ValueValidation,
            ),
            (
                "bench --images d --preset fast --runs 1 --warmup -1",
                ErrorKind::UnknownArgument,
            ),
            (
                "bench --images d --preset fast --runs 1 --duration-secs 0",
                ErrorKind::ValueValidation,
            ),
            (
                "bench --images d --preset fast --runs 1 --format xml",
                ErrorKind::InvalidValue,
            ),
            ("--bogus", ErrorKind::UnknownArgument),
            ("--config", ErrorKind::InvalidValue),
            ("serve", ErrorKind::InvalidSubcommand),
        ];
        for (line, kind) in cases {
            assert_eq!(parse(line).unwrap_err().kind(), kind, "{line}");
        }
    }

    #[test]
    fn help_and_version_are_not_failures() {
        for (line, kind) in [
            ("--help", ErrorKind::DisplayHelp),
            ("--version", ErrorKind::DisplayVersion),
        ] {
            let error = parse(line).unwrap_err();
            assert_eq!((error.kind(), error.use_stderr()), (kind, false), "{line}");
        }
    }

    #[test]
    fn presets_map_to_the_task_presets() {
        let cases = [
            (PresetArg::Fast, Preset::Fast, "fast"),
            (PresetArg::Objects, Preset::Objects, "objects"),
            (PresetArg::Full, Preset::Full, "full"),
        ];
        for (arg, preset, name) in cases {
            assert_eq!((arg.preset(), arg.name()), (preset, name));
        }
    }

    #[test]
    fn picks_the_config_path_in_order_flag_env_default() {
        let flag = Path::new("flag.toml");
        let cases = [
            (None, None, "./lens.local.toml"),
            (None, Some(""), "./lens.local.toml"),
            (None, Some("env.toml"), "env.toml"),
            (Some(flag), None, "flag.toml"),
            (Some(flag), Some("env.toml"), "flag.toml"),
        ];
        for (flag, env, expected) in cases {
            let path = config_path(flag, env.map(str::to_owned));
            assert_eq!(path, PathBuf::from(expected));
        }
    }
}
