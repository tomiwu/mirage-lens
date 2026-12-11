//! The command line.

use std::path::PathBuf;

/// The config path when neither the flag nor `LENS_CONFIG` names one.
pub const DEFAULT_CONFIG: &str = "./lens.local.toml";

/// The flag that names the config file.
const CONFIG_FLAG: &str = "--config";

/// The parsed command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// Path of the config file.
    pub config: PathBuf,
}

/// Error in the command line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ArgsError {
    /// An argument that the program does not know.
    #[error("unknown argument: {0}")]
    Unknown(String),
    /// The flag needs exactly one value.
    #[error("--config needs exactly one file name")]
    ConfigValue,
}

/// The value after `--config`. Only one value may follow.
fn config_value(rest: &[String]) -> Result<Option<&str>, ArgsError> {
    match rest {
        [value] => Ok(Some(value)),
        _ => Err(ArgsError::ConfigValue),
    }
}

/// The path from the flag, if the command line has the flag.
fn config_flag(args: &[String]) -> Result<Option<&str>, ArgsError> {
    match args {
        [] => Ok(None),
        [flag, rest @ ..] if flag == CONFIG_FLAG => config_value(rest),
        [other, ..] => Err(ArgsError::Unknown(other.clone())),
    }
}

/// Read the command line. The flag wins over `env_config` (the value of `LENS_CONFIG`). An empty
/// `env_config` counts as unset. The default is `./lens.local.toml`.
pub fn parse_args(args: &[String], env_config: Option<String>) -> Result<Args, ArgsError> {
    let path = config_flag(args)?
        .map(str::to_owned)
        .or(env_config.filter(|value| !value.is_empty()))
        .unwrap_or_else(|| DEFAULT_CONFIG.to_owned());
    Ok(Args {
        config: PathBuf::from(path),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    fn config_of(args: &[&str], env: Option<&str>) -> Result<String, ArgsError> {
        parse_args(&strings(args), env.map(str::to_owned))
            .map(|parsed| parsed.config.display().to_string())
    }

    #[test]
    fn picks_the_config_path_in_order_flag_env_default() {
        let cases = [
            (&[][..], None, "./lens.local.toml"),
            (&[][..], Some(""), "./lens.local.toml"),
            (&[][..], Some("env.toml"), "env.toml"),
            (&["--config", "flag.toml"][..], None, "flag.toml"),
            (
                &["--config", "flag.toml"][..],
                Some("env.toml"),
                "flag.toml",
            ),
        ];
        for (args, env, expected) in cases {
            assert_eq!(config_of(args, env).as_deref(), Ok(expected), "{args:?}");
        }
    }

    #[test]
    fn rejects_bad_command_lines() {
        let cases = [
            (&["--config"][..], ArgsError::ConfigValue),
            (&["--config", "a", "b"][..], ArgsError::ConfigValue),
            (&["--bogus"][..], ArgsError::Unknown("--bogus".to_owned())),
            (
                &["file.toml"][..],
                ArgsError::Unknown("file.toml".to_owned()),
            ),
        ];
        for (args, expected) in cases {
            assert_eq!(config_of(args, None), Err(expected), "{args:?}");
        }
    }
}
