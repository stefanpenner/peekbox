//! TOML config. Users and the client secret path stay in the auth directory.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use peekbox_auth::Directory;
use peekbox_store::S3Config;
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

use crate::error::Error;

const MAX_TOML: usize = 1_048_576;
const DEFAULT_LISTEN: &str = "[::]:993";
const DEFAULT_METRICS: &str = "127.0.0.1:9090";
const DEFAULT_POLL: u64 = 30;
const DEFAULT_PIN: u64 = 86_400;
const MAX_URL: usize = 2048;

/// Listener addresses, pin limits, and the auth directory.
#[derive(Clone, Debug)]
#[must_use]
pub struct Settings {
    listen: SocketAddr,
    metrics: SocketAddr,
    plain: Option<SocketAddr>,
    idle_poll: Duration,
    max_pin_secs: u64,
    directory: Directory,
}

impl Settings {
    /// Build settings. `idle_poll_secs` and `max_pin_secs` must be at least 1.
    ///
    /// # Errors
    ///
    /// [`Error::config`] when a limit is 0.
    pub fn try_new(
        listen: SocketAddr,
        metrics: SocketAddr,
        plain: Option<SocketAddr>,
        idle_poll_secs: u64,
        max_pin_secs: u64,
        directory: Directory,
    ) -> Result<Self, Error> {
        if idle_poll_secs < 1 || max_pin_secs < 1 {
            return Err(Error::config());
        }
        Ok(Self {
            listen,
            metrics,
            plain,
            idle_poll: Duration::from_secs(idle_poll_secs),
            max_pin_secs,
            directory,
        })
    }

    /// TLS listen address.
    #[must_use]
    pub const fn listen(&self) -> SocketAddr {
        self.listen
    }

    /// Metrics listen address.
    #[must_use]
    pub const fn metrics(&self) -> SocketAddr {
        self.metrics
    }

    /// Plain listen address. `None` means no plain socket.
    #[must_use]
    pub const fn plain(&self) -> Option<SocketAddr> {
        self.plain
    }

    /// How long a socket waits before an IDLE poll.
    #[must_use]
    pub const fn idle_poll(&self) -> Duration {
        self.idle_poll
    }

    /// Pin age limit in seconds.
    #[must_use]
    pub const fn max_pin_secs(&self) -> u64 {
        self.max_pin_secs
    }

    /// Auth directory.
    pub const fn directory(&self) -> &Directory {
        &self.directory
    }
}

/// Files, optional store, and [`Settings`].
#[must_use]
pub struct Config {
    settings: Settings,
    cert_file: PathBuf,
    key_file: PathBuf,
    store: Option<StoreConfig>,
}

impl Config {
    /// Load a server config from TOML text.
    ///
    /// Absent `listen` is `[::]:993`. Absent `metrics` is `127.0.0.1:9090`.
    /// Absent `idle_poll_secs` is 30. Absent `max_pin_secs` is 86400.
    ///
    /// # Errors
    ///
    /// [`Error::config`] when the text is not a peekbox config.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TOML || text.contains('\0') {
            return Err(Error::config());
        }
        let raw: RawConfig = toml::from_str(text).map_err(|_| Error::config())?;
        let directory = Directory::from_toml(&auth_text(&raw)?).map_err(|_| Error::config())?;
        let listen = parse_addr(raw.listen.as_deref().unwrap_or(DEFAULT_LISTEN))?;
        let metrics = parse_addr(raw.metrics.as_deref().unwrap_or(DEFAULT_METRICS))?;
        let plain = match raw.plain.as_deref() {
            Some(text) => Some(parse_addr(text)?),
            None => None,
        };
        let settings = Settings::try_new(
            listen,
            metrics,
            plain,
            raw.idle_poll_secs.unwrap_or(DEFAULT_POLL),
            raw.max_pin_secs.unwrap_or(DEFAULT_PIN),
            directory,
        )?;
        let store = match raw.store {
            Some(store) => Some(StoreConfig::try_from_raw(store)?),
            None => None,
        };
        Ok(Self {
            settings,
            cert_file: PathBuf::from(raw.cert_file),
            key_file: PathBuf::from(raw.key_file),
            store,
        })
    }

    /// Runtime settings. This clones the directory.
    pub fn settings(&self) -> Settings {
        self.settings.clone()
    }

    /// Certificate PEM path.
    #[must_use]
    pub fn cert_file(&self) -> &Path {
        &self.cert_file
    }

    /// Private key PEM path.
    #[must_use]
    pub fn key_file(&self) -> &Path {
        &self.key_file
    }

    /// Take the store settings. A second call returns `None`.
    #[must_use]
    pub fn take_store(&mut self) -> Option<StoreConfig> {
        self.store.take()
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Config")
            .field("listen", &self.settings.listen())
            .field("metrics", &self.settings.metrics())
            .field("plain", &self.settings.plain())
            .field("idle_poll_secs", &self.settings.idle_poll().as_secs())
            .field("max_pin_secs", &self.settings.max_pin_secs())
            .field("cert_file", &self.cert_file)
            .field("key_file", &self.key_file)
            .field("directory", self.settings.directory())
            .field(
                "store",
                &self.store.as_ref().map(|store| store.bucket.as_str()),
            )
            .finish()
    }
}

/// S3 reader settings. Drop zeros the keys.
#[must_use]
pub struct StoreConfig {
    bucket: String,
    endpoint: String,
    region: String,
    access_key: String,
    secret_key: String,
    prefix: String,
    state_dir: PathBuf,
}

impl StoreConfig {
    /// Move the keys into an [`S3Config`].
    #[must_use]
    pub fn into_s3(mut self) -> S3Config {
        let secret_key = std::mem::take(&mut self.secret_key);
        let access_key = std::mem::take(&mut self.access_key);
        S3Config {
            bucket: self.bucket.clone(),
            endpoint: self.endpoint.clone(),
            region: self.region.clone(),
            access_key,
            secret_key,
            prefix: self.prefix.clone(),
            state_dir: self.state_dir.clone(),
        }
    }

    fn try_from_raw(raw: RawStore) -> Result<Self, Error> {
        if raw.bucket.is_empty()
            || raw.access_key.is_empty()
            || raw.secret_key.is_empty()
            || raw.state_dir.is_empty()
            || !endpoint_ok(&raw.endpoint)
        {
            let mut secret = raw.secret_key;
            secret.zeroize();
            return Err(Error::config());
        }
        Ok(Self {
            bucket: raw.bucket,
            endpoint: raw.endpoint,
            region: raw.region,
            access_key: raw.access_key,
            secret_key: raw.secret_key,
            prefix: raw.prefix,
            state_dir: PathBuf::from(raw.state_dir),
        })
    }
}

impl Drop for StoreConfig {
    fn drop(&mut self) {
        self.secret_key.zeroize();
        self.access_key.zeroize();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    #[serde(default)]
    listen: Option<String>,
    #[serde(default)]
    metrics: Option<String>,
    #[serde(default)]
    plain: Option<String>,
    #[serde(default)]
    idle_poll_secs: Option<u64>,
    #[serde(default)]
    max_pin_secs: Option<u64>,
    cert_file: String,
    key_file: String,
    #[serde(default)]
    store: Option<RawStore>,
    introspection_url: String,
    client_id: String,
    client_secret_file: String,
    users: Vec<RawUser>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct RawUser {
    name: String,
    password_hash: String,
    accounts: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawStore {
    bucket: String,
    endpoint: String,
    #[serde(default)]
    region: String,
    access_key: String,
    secret_key: String,
    #[serde(default)]
    prefix: String,
    state_dir: String,
}

#[derive(Serialize)]
struct AuthToml<'a> {
    introspection_url: &'a str,
    client_id: &'a str,
    client_secret_file: &'a str,
    users: &'a [RawUser],
}

fn auth_text(raw: &RawConfig) -> Result<String, Error> {
    if raw.cert_file.is_empty() || raw.key_file.is_empty() {
        return Err(Error::config());
    }
    let doc = AuthToml {
        introspection_url: &raw.introspection_url,
        client_id: &raw.client_id,
        client_secret_file: &raw.client_secret_file,
        users: &raw.users,
    };
    toml::to_string(&doc).map_err(|_| Error::config())
}

fn parse_addr(text: &str) -> Result<SocketAddr, Error> {
    text.parse().map_err(|_| Error::config())
}

fn endpoint_ok(url: &str) -> bool {
    if url.len() > MAX_URL || url.chars().any(char::is_whitespace) {
        return false;
    }
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split('/').next().unwrap_or("");
    !host.is_empty() && !host.contains('@')
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use super::{Config, Settings};

    const MARKER_HASH: &str = "marker-hash-value";
    const MARKER_SECRET: &str = "marker-secret-value";

    fn sample() -> String {
        format!(
            "cert_file = \"cert.pem\"\n\
             key_file = \"key.pem\"\n\
             introspection_url = \"http://127.0.0.1:9/introspect\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/peekbox-client-secret\"\n\
             \n\
             [store]\n\
             bucket = \"mail\"\n\
             endpoint = \"http://127.0.0.1:3900\"\n\
             region = \"garage\"\n\
             access_key = \"reader\"\n\
             secret_key = \"{MARKER_SECRET}\"\n\
             prefix = \"\"\n\
             state_dir = \"/tmp/peekbox-state\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"{MARKER_HASH}\"\n\
             accounts = [\"ada\"]\n"
        )
    }

    #[test]
    fn defaults_and_debug_hide_secrets() {
        let config = Config::from_toml(&sample()).expect("config");
        assert_eq!(
            config.settings().listen(),
            "[::]:993".parse::<SocketAddr>().expect("listen")
        );
        assert_eq!(
            config.settings().metrics(),
            "127.0.0.1:9090".parse::<SocketAddr>().expect("metrics")
        );
        assert_eq!(config.settings().idle_poll().as_secs(), 30);
        assert_eq!(config.settings().max_pin_secs(), 86_400);
        assert!(config.settings().plain().is_none());
        let rendered = format!("{config:?}");
        assert!(!rendered.contains(MARKER_HASH), "{rendered}");
        assert!(!rendered.contains(MARKER_SECRET), "{rendered}");
        assert!(!rendered.contains("reader"), "{rendered}");
    }

    #[test]
    fn rejects_bad_config_without_echo() {
        let bad = format!(
            "cert_file = \"cert.pem\"\n\
             key_file = \"key.pem\"\n\
             idle_poll_secs = 0\n\
             introspection_url = \"http://127.0.0.1:9/introspect\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/s\"\n\
             extra = \"{MARKER_SECRET}\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"{MARKER_HASH}\"\n\
             accounts = [\"ada\"]\n"
        );
        let error = Config::from_toml(&bad).expect_err("config");
        let rendered = format!("{error} {error:?}");
        assert!(!rendered.contains(MARKER_HASH), "{rendered}");
        assert!(!rendered.contains(MARKER_SECRET), "{rendered}");
    }

    #[test]
    fn rejects_a_zero_pin() {
        let config = Config::from_toml(&sample()).expect("config");
        let error = Settings::try_new(
            config.settings().listen(),
            config.settings().metrics(),
            None,
            30,
            0,
            config.settings().directory().clone(),
        )
        .expect_err("pin");
        assert_eq!(error, crate::Error::config());
    }
}
