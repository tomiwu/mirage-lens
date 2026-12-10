//! Local config file: camera URL, credentials and options. Secrets never reach a log or an error.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Deserializer};
use url::Url;

use crate::overlay::DrawOptions;
use crate::task::Preset;

/// Text that replaces a secret in every output.
const MASK: &str = "***";
/// Text that `redact_url` returns for an input that is not a URL.
const INVALID_URL: &str = "<invalid url>";
/// Query keys whose values are secret. The match ignores case.
const SECRET_KEYS: [&str; 7] = [
    "user", "username", "pass", "password", "pwd", "token", "key",
];

/// A value that never shows itself. `Debug` and `Display` print `***`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    /// Wrap a value.
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Return the value. This is the only way to read it.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

impl<T> fmt::Display for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

impl<'de> Deserialize<'de> for Secret<String> {
    /// A wrong type gives a fixed message. The message never holds the bad value.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)
            .map(Self)
            .map_err(|_| serde::de::Error::custom("must be a string"))
    }
}

/// User name and password of the camera.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The user name.
    pub username: Secret<String>,
    /// The password. It is empty when none was given.
    pub password: Secret<String>,
}

impl fmt::Display for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASK)
    }
}

/// An error of the config module. No variant holds a secret.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("cannot read config file `{path}`: {source}")]
    Io {
        /// Path of the file.
        path: String,
        /// The cause.
        source: std::io::Error,
    },
    /// The text is not valid TOML, or a key is wrong, unknown or missing.
    #[error("invalid config: {0}")]
    Parse(String),
    /// The camera URL does not parse.
    #[error("invalid camera URL: {0}")]
    InvalidUrl(url::ParseError),
    /// The camera URL has a scheme other than `rtsp` or `rtsps`.
    #[error("camera URL scheme must be rtsp or rtsps, got `{0}`")]
    UnsupportedScheme(String),
    /// The camera URL has no host.
    #[error("camera URL has no host")]
    MissingHost,
    /// A password is set but no user name.
    #[error("camera password is set but no user name")]
    MissingUsername,
}

/// The camera: a URL without user info, and the credentials.
#[derive(Clone, PartialEq, Eq)]
pub struct Camera {
    /// The URL without user info.
    pub target: Url,
    /// The credentials, when the URL or the fields gave them.
    pub credentials: Option<Credentials>,
}

impl Camera {
    /// Build a camera. The fields win over the user info of the URL.
    pub fn new(
        url: &str,
        username: Option<Secret<String>>,
        password: Option<Secret<String>>,
    ) -> Result<Self, ConfigError> {
        let mut target = Url::parse(url).map_err(ConfigError::InvalidUrl)?;
        check_target(&target)?;
        let (url_user, url_pass) = take_user_info(&mut target);
        let credentials = merge_credentials(url_user, url_pass, username, password)?;
        Ok(Self {
            target,
            credentials,
        })
    }
}

impl fmt::Debug for Camera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Camera")
            .field("target", &redact_url(self.target.as_str()))
            .field("credentials", &self.credentials)
            .finish()
    }
}

impl fmt::Display for Camera {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&redact_url(self.target.as_str()))
    }
}

/// Settings of the inference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InferenceConfig {
    /// The start preset.
    pub preset: Preset,
}

/// Settings of the user interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    /// Age in milliseconds up to which the overlay is fully visible.
    pub fade_after_ms: u64,
    /// Time in milliseconds in which the overlay fades out.
    pub fade_over_ms: u64,
}

impl Default for UiConfig {
    /// The fade times of `DrawOptions::default()`.
    fn default() -> Self {
        let draw = DrawOptions::default();
        Self {
            fade_after_ms: draw.fade_after_ms,
            fade_over_ms: draw.fade_over_ms,
        }
    }
}

/// The whole config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The camera.
    pub camera: Camera,
    /// The inference settings.
    pub inference: InferenceConfig,
    /// The UI settings.
    pub ui: UiConfig,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCamera {
    url: String,
    username: Option<Secret<String>>,
    password: Option<Secret<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    camera: RawCamera,
    #[serde(default)]
    inference: InferenceConfig,
    #[serde(default)]
    ui: UiConfig,
}

impl Config {
    /// Parse the config from TOML text.
    pub fn from_toml(text: &str) -> Result<Self, ConfigError> {
        let raw: RawConfig =
            toml::from_str(text).map_err(|e| ConfigError::Parse(e.message().to_owned()))?;
        let camera = raw.camera;
        Ok(Self {
            camera: Camera::new(&camera.url, camera.username, camera.password)?,
            inference: raw.inference,
            ui: raw.ui,
        })
    }

    /// Read and parse the config file.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Self::from_toml(&text)
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "camera {}, preset {:?}",
            self.camera, self.inference.preset
        )
    }
}

/// Return a warning when group or others can read the file with the mode `mode`.
pub fn file_mode_warning(mode: u32) -> Option<String> {
    (mode & 0o077 != 0).then(|| {
        format!(
            "config file mode is {:03o}: group or others can read it; run `chmod 600`",
            mode & 0o777
        )
    })
}

/// Return the URL without user info and without the values of secret query keys.
///
/// Use it for every log line and error text that shows a URL.
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return INVALID_URL.to_owned();
    };
    strip_user_info(&mut url);
    redact_query(&mut url);
    url.into()
}

fn check_target(url: &Url) -> Result<(), ConfigError> {
    match (url.scheme(), url.host()) {
        ("rtsp" | "rtsps", Some(_)) => Ok(()),
        ("rtsp" | "rtsps", None) => Err(ConfigError::MissingHost),
        (other, _) => Err(ConfigError::UnsupportedScheme(other.to_owned())),
    }
}

fn strip_user_info(url: &mut Url) {
    // Both calls fail only for a URL that cannot have user info. Then there is nothing to remove.
    let _ = url.set_username("");
    let _ = url.set_password(None);
}

/// Remove the user info from `url` and return it, decoded.
fn take_user_info(url: &mut Url) -> (Option<Secret<String>>, Option<Secret<String>>) {
    let user = Some(percent_decode(url.username())).filter(|name| !name.is_empty());
    let pass = url.password().map(percent_decode);
    strip_user_info(url);
    (user.map(Secret::new), pass.map(Secret::new))
}

fn merge_credentials(
    url_user: Option<Secret<String>>,
    url_pass: Option<Secret<String>>,
    field_user: Option<Secret<String>>,
    field_pass: Option<Secret<String>>,
) -> Result<Option<Credentials>, ConfigError> {
    match (field_user.or(url_user), field_pass.or(url_pass)) {
        (None, None) => Ok(None),
        (Some(username), password) => Ok(Some(Credentials {
            username,
            password: password.unwrap_or_default(),
        })),
        (None, Some(_)) => Err(ConfigError::MissingUsername),
    }
}

fn redact_query(url: &mut Url) {
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(key, value)| redact_pair(&key, &value))
        .collect();
    if !pairs.is_empty() {
        url.query_pairs_mut().clear().extend_pairs(pairs);
    }
}

fn redact_pair(key: &str, value: &str) -> (String, String) {
    let secret = SECRET_KEYS
        .iter()
        .any(|name| name.eq_ignore_ascii_case(key));
    (key.to_owned(), if secret { MASK } else { value }.to_owned())
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let (value, width) = decode_escape(bytes, index).map_or((byte, 1), |value| (value, 3));
        out.push(value);
        index += width;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Decode the escape `%XY` that starts at `index`. Return `None` when there is none.
fn decode_escape(bytes: &[u8], index: usize) -> Option<u8> {
    let Some([b'%', high, low, ..]) = bytes.get(index..) else {
        return None;
    };
    let value = char::from(*high).to_digit(16)? * 16 + char::from(*low).to_digit(16)?;
    u8::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = include_str!("../../../lens.example.toml");
    const GITIGNORE: &str = include_str!("../../../.gitignore");
    const PASSWORD: &str = "change-me";
    const USER: &str = "viewer";

    fn assert_no_secret(text: &str) {
        assert!(!text.contains(PASSWORD), "password in `{text}`");
        assert!(!text.contains(USER), "user name in `{text}`");
    }

    fn config_with(camera: &str) -> String {
        format!("[camera]\n{camera}\n")
    }

    fn secret(text: &str) -> Secret<String> {
        Secret::new(text.to_owned())
    }

    #[test]
    fn parses_the_example_file() {
        let config = Config::from_toml(EXAMPLE).unwrap();
        assert_eq!(
            config.camera.target.as_str(),
            "rtsp://192.0.2.10:554/cam/realmonitor?channel=1&subtype=1"
        );
        let credentials = config.camera.credentials.unwrap();
        assert_eq!(credentials.username.expose(), USER);
        assert_eq!(credentials.password.expose(), PASSWORD);
        assert_eq!(config.inference.preset, Preset::Objects);
        assert_eq!(
            config.ui,
            UiConfig {
                fade_after_ms: 1000,
                fade_over_ms: 1000
            }
        );
    }

    #[test]
    fn example_file_uses_only_documentation_addresses() {
        assert!(EXAMPLE.contains("192.0.2."));
        assert!(!EXAMPLE.contains("192.168."));
    }

    #[test]
    fn gitignore_ignores_the_local_config() {
        let lines: Vec<&str> = GITIGNORE.lines().map(str::trim).collect();
        assert!(lines.contains(&"*.local.toml"));
        assert!(lines.contains(&"/lens.local.toml"));
    }

    #[test]
    fn secret_prints_a_mask_only() {
        let secret = Secret::new(PASSWORD.to_owned());
        assert_eq!(format!("{secret:?}"), "***");
        assert_eq!(format!("{secret}"), "***");
        assert_eq!(secret.expose(), PASSWORD);
    }

    #[test]
    fn debug_and_display_hide_secrets() {
        let config = Config::from_toml(EXAMPLE).unwrap();
        let credentials = config.camera.credentials.clone().unwrap();
        for text in [
            format!("{config:?}"),
            format!("{config:#?}"),
            format!("{config}"),
            format!("{:?}", config.camera),
            format!("{}", config.camera),
            format!("{credentials:?}"),
            format!("{credentials}"),
        ] {
            assert_no_secret(&text);
        }
        assert_eq!(format!("{credentials}"), "***");
    }

    #[test]
    fn debug_hides_secrets_of_the_url() {
        let text = config_with("url = \"rtsp://viewer:change-me@192.0.2.10/s?password=change-me\"");
        let config = Config::from_toml(&text).unwrap();
        assert_no_secret(&format!("{config:?}"));
        assert_no_secret(&format!("{config}"));
    }

    #[test]
    fn redact_url_table() {
        let cases = [
            (
                "rtsp://viewer:change-me@192.0.2.10:554/cam",
                "rtsp://192.0.2.10:554/cam",
            ),
            ("rtsp://viewer@192.0.2.10/cam", "rtsp://192.0.2.10/cam"),
            (
                "rtsp://192.0.2.10/cam?channel=1&user=viewer&password=change-me&subtype=1",
                "rtsp://192.0.2.10/cam?channel=1&user=***&password=***&subtype=1",
            ),
            (
                "rtsp://192.0.2.10/cam?PASSWORD=change-me&Token=abc&KEY=k&pwd=p&pass=q&username=u",
                "rtsp://192.0.2.10/cam?PASSWORD=***&Token=***&KEY=***&pwd=***&pass=***&username=***",
            ),
            (
                "rtsp://192.0.2.10:554/cam/realmonitor?channel=1&subtype=1",
                "rtsp://192.0.2.10:554/cam/realmonitor?channel=1&subtype=1",
            ),
            ("rtsp://192.0.2.10/cam", "rtsp://192.0.2.10/cam"),
            ("not a url with change-me", "<invalid url>"),
        ];
        for (input, expected) in cases {
            assert_eq!(redact_url(input), expected, "input `{input}`");
        }
    }

    #[test]
    fn moves_user_info_into_credentials() {
        let text = config_with("url = \"rtsps://viewer:change-me@192.0.2.10/cam\"");
        let camera = Config::from_toml(&text).unwrap().camera;
        assert_eq!(camera.target.as_str(), "rtsps://192.0.2.10/cam");
        let credentials = camera.credentials.unwrap();
        assert_eq!(credentials.username.expose(), USER);
        assert_eq!(credentials.password.expose(), PASSWORD);
    }

    #[test]
    fn decodes_percent_escapes_in_user_info() {
        let camera = Camera::new("rtsp://a%40b:p%2Fw%zz%4@192.0.2.10/cam", None, None).unwrap();
        let credentials = camera.credentials.unwrap();
        assert_eq!(credentials.username.expose(), "a@b");
        assert_eq!(credentials.password.expose(), "p/w%zz%4");
    }

    #[test]
    fn fields_win_over_user_info() {
        let camera = Camera::new(
            "rtsp://old:oldpass@192.0.2.10/cam",
            Some(secret("new")),
            Some(secret("newpass")),
        )
        .unwrap();
        let credentials = camera.credentials.unwrap();
        assert_eq!(credentials.username.expose(), "new");
        assert_eq!(credentials.password.expose(), "newpass");
    }

    #[test]
    fn fields_fill_in_what_the_url_lacks() {
        let camera = Camera::new("rtsp://viewer@192.0.2.10/cam", None, Some(secret("pw"))).unwrap();
        let credentials = camera.credentials.unwrap();
        assert_eq!(credentials.username.expose(), USER);
        assert_eq!(credentials.password.expose(), "pw");
    }

    #[test]
    fn user_name_alone_gives_an_empty_password() {
        let camera = Camera::new("rtsp://192.0.2.10/cam", Some(secret("u")), None).unwrap();
        assert_eq!(camera.credentials.unwrap().password.expose(), "");
    }

    #[test]
    fn no_credentials_when_none_are_given() {
        let camera = Camera::new("rtsp://192.0.2.10/cam", None, None).unwrap();
        assert_eq!(camera.credentials, None);
    }

    #[test]
    fn password_without_user_name_is_an_error() {
        let error = Camera::new("rtsp://192.0.2.10/cam", None, Some(secret(PASSWORD))).unwrap_err();
        assert!(matches!(error, ConfigError::MissingUsername));
        assert_no_secret(&error.to_string());
    }

    #[test]
    fn defaults_apply_when_sections_are_missing() {
        let config = Config::from_toml(&config_with("url = \"rtsp://192.0.2.10/cam\"")).unwrap();
        assert_eq!(
            config.inference,
            InferenceConfig {
                preset: Preset::Objects
            }
        );
        assert_eq!(
            config.ui,
            UiConfig {
                fade_after_ms: 1000,
                fade_over_ms: 1000
            }
        );
    }

    #[test]
    fn reads_every_preset() {
        for (name, preset) in [
            ("fast", Preset::Fast),
            ("objects", Preset::Objects),
            ("full", Preset::Full),
        ] {
            let text = format!(
                "[camera]\nurl = \"rtsp://192.0.2.10/cam\"\n[inference]\npreset = \"{name}\"\n"
            );
            assert_eq!(Config::from_toml(&text).unwrap().inference.preset, preset);
        }
    }

    #[test]
    fn rejects_a_wrong_scheme() {
        let text = config_with("url = \"http://viewer:change-me@192.0.2.10/cam\"");
        let error = Config::from_toml(&text).unwrap_err();
        assert!(matches!(&error, ConfigError::UnsupportedScheme(s) if s == "http"));
        assert_no_secret(&error.to_string());
    }

    #[test]
    fn rejects_a_url_without_host() {
        let error = Camera::new("rtsp:///cam", None, None).unwrap_err();
        assert!(matches!(error, ConfigError::MissingHost));
    }

    #[test]
    fn rejects_a_url_that_does_not_parse() {
        let error =
            Camera::new("rtsp://viewer:change-me@192.0.2.10:99999/cam", None, None).unwrap_err();
        assert!(matches!(error, ConfigError::InvalidUrl(_)));
        assert_no_secret(&error.to_string());
    }

    #[test]
    fn rejects_a_missing_camera_url() {
        let error = Config::from_toml("[camera]\nusername = \"viewer\"\n").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Parse(m) if m.contains("url")),
            "{error}"
        );
        assert_no_secret(&error.to_string());
    }

    #[test]
    fn rejects_a_missing_camera_section() {
        let error = Config::from_toml("[ui]\nfade_after_ms = 1\n").unwrap_err();
        assert!(
            matches!(&error, ConfigError::Parse(m) if m.contains("camera")),
            "{error}"
        );
    }

    #[test]
    fn rejects_unknown_keys() {
        for text in [
            "[camera]\nurl = \"rtsp://192.0.2.10/c\"\npasword = \"change-me\"\n",
            "[camera]\nurl = \"rtsp://192.0.2.10/c\"\n[ui]\nfade_ms = 1\n",
            "[camera]\nurl = \"rtsp://192.0.2.10/c\"\n[inference]\nmodel = \"x\"\n",
            "[camera]\nurl = \"rtsp://192.0.2.10/c\"\n[other]\na = 1\n",
        ] {
            let error = Config::from_toml(text).unwrap_err();
            assert!(
                matches!(&error, ConfigError::Parse(m) if m.contains("unknown")),
                "{error}"
            );
            assert_no_secret(&error.to_string());
        }
    }

    #[test]
    fn rejects_a_bad_preset() {
        let text = "[camera]\nurl = \"rtsp://192.0.2.10/c\"\n[inference]\npreset = \"slow\"\n";
        let error = Config::from_toml(text).unwrap_err();
        assert!(
            matches!(&error, ConfigError::Parse(m) if m.contains("slow")),
            "{error}"
        );
    }

    #[test]
    fn a_password_of_the_wrong_type_is_not_echoed() {
        let text = "[camera]\nurl = \"rtsp://192.0.2.10/c\"\nusername = \"u\"\npassword = 123456\n";
        let error = Config::from_toml(text).unwrap_err();
        assert!(!error.to_string().contains("123456"), "{error}");
        assert!(error.to_string().contains("must be a string"), "{error}");
    }

    #[test]
    fn rejects_text_that_is_not_toml() {
        let error = Config::from_toml("[camera\nurl = ").unwrap_err();
        assert!(matches!(error, ConfigError::Parse(_)));
    }

    #[test]
    fn load_reads_a_file() {
        let path = std::env::temp_dir().join(format!("lens-config-{}.toml", std::process::id()));
        std::fs::write(&path, EXAMPLE).unwrap();
        let loaded = Config::load(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap(), Config::from_toml(EXAMPLE).unwrap());
    }

    #[test]
    fn load_reports_a_missing_file() {
        let path = std::env::temp_dir().join("lens-config-missing-0.toml");
        let error = Config::load(&path).unwrap_err();
        assert!(matches!(error, ConfigError::Io { .. }));
        assert!(error.to_string().contains("lens-config-missing-0.toml"));
    }

    #[test]
    fn file_mode_warning_table() {
        let cases = [
            (0o600, false),
            (0o640, true),
            (0o644, true),
            (0o700, false),
            (0o601, true),
        ];
        for (mode, warns) in cases {
            assert_eq!(file_mode_warning(mode).is_some(), warns, "mode {mode:o}");
        }
        assert!(file_mode_warning(0o100_644).unwrap().contains("644"));
    }
}
