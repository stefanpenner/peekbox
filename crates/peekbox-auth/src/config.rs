//! Auth config. Each user has a name, an argon2 PHC string, and account tokens.

use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::Error;

const MAX_TOML: usize = 1_048_576;
const MAX_NAME: usize = 255;
const MAX_URL: usize = 2048;

/// One IMAP user and the accounts that user may read.
#[derive(Clone, PartialEq, Eq)]
#[must_use]
pub struct User {
    name: String,
    accounts: Vec<String>,
    password_hash: String,
}

impl User {
    /// IMAP user name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Account tokens this user may read.
    #[must_use]
    pub fn accounts(&self) -> &[String] {
        &self.accounts
    }

    pub(crate) fn password_hash(&self) -> &str {
        &self.password_hash
    }
}

impl fmt::Debug for User {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("User")
            .field("name", &self.name)
            .field("accounts", &self.accounts)
            .finish_non_exhaustive()
    }
}

/// Users plus the Authelia introspection client.
/// The client secret is a file path, not a value in this struct.
#[derive(Clone, PartialEq, Eq)]
#[must_use]
pub struct Directory {
    users: Vec<User>,
    introspection_url: String,
    client_id: String,
    client_secret_file: PathBuf,
}

impl fmt::Debug for Directory {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Directory")
            .field("users", &self.users)
            .field("introspection_url", &self.introspection_url)
            .field("client_id", &self.client_id)
            .field("client_secret_file", &self.client_secret_file)
            .finish()
    }
}

impl Directory {
    /// Load auth config from TOML text.
    ///
    /// # Errors
    ///
    /// [`Error::config`] when the text is not the auth config.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_TOML || text.contains('\0') {
            return Err(Error::config());
        }
        let raw: RawConfig = toml::from_str(text).map_err(|_| Error::config())?;
        validate(raw)
    }

    /// Introspection URL.
    #[must_use]
    pub fn introspection_url(&self) -> &str {
        &self.introspection_url
    }

    /// OAuth client id.
    #[must_use]
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Path of the OAuth client secret. The file is read on each token check.
    #[must_use]
    pub fn client_secret_file(&self) -> &Path {
        &self.client_secret_file
    }

    /// Configured users.
    pub fn users(&self) -> &[User] {
        &self.users
    }

    pub(crate) fn user(&self, name: &str) -> Option<&User> {
        self.users.iter().find(|user| user.name == name)
    }

    pub(crate) fn first(&self) -> Option<&User> {
        self.users.first()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    introspection_url: String,
    client_id: String,
    client_secret_file: PathBuf,
    users: Vec<RawUser>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUser {
    name: String,
    password_hash: String,
    accounts: Vec<String>,
}

fn validate(raw: RawConfig) -> Result<Directory, Error> {
    if !url_ok(&raw.introspection_url) || !client_id_ok(&raw.client_id) {
        return Err(Error::config());
    }
    if raw.client_secret_file.as_os_str().is_empty() {
        return Err(Error::config());
    }
    let mut names = Vec::with_capacity(raw.users.len());
    let mut users = Vec::with_capacity(raw.users.len());
    for user in raw.users {
        if !user_ok(&user) || names.iter().any(|name| name == &user.name) {
            return Err(Error::config());
        }
        names.push(user.name.clone());
        users.push(User {
            name: user.name,
            accounts: user.accounts,
            password_hash: user.password_hash,
        });
    }
    Ok(Directory {
        users,
        introspection_url: raw.introspection_url,
        client_id: raw.client_id,
        client_secret_file: raw.client_secret_file,
    })
}

fn client_id_ok(client_id: &str) -> bool {
    !client_id.is_empty() && client_id.len() <= MAX_NAME && !client_id.contains(':')
}

fn user_ok(user: &RawUser) -> bool {
    name_ok(&user.name)
        && !user.password_hash.is_empty()
        && !user.accounts.is_empty()
        && user.accounts.iter().all(|account| account_ok(account))
}

// The wire name is the account, one slash, and the mailbox.
fn account_ok(account: &str) -> bool {
    name_ok(account) && !account.contains('/')
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && !name.contains('\0')
}

/// `true` when the text is at most 2048 bytes, has no whitespace, and is http or https.
/// The host must be present and must not contain `@`.
#[must_use]
pub fn url_ok(url: &str) -> bool {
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
    use super::Directory;
    use crate::error::Error;

    fn sample(url: &str) -> String {
        format!(
            "introspection_url = \"{url}\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/peekbox-auth-secret\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"$argon2id$v=19$m=8,t=1,p=1$c29tZXNhbHQ$aaaa\"\n\
             accounts = [\"ada\", \"shared\"]\n"
        )
    }

    #[test]
    fn loads_users_and_client_path() {
        let directory = Directory::from_toml(&sample("http://127.0.0.1:9/introspect"))
            .expect("config should load");
        assert_eq!(directory.users().len(), 1);
        assert_eq!(directory.users()[0].name(), "ada");
        assert_eq!(directory.users()[0].accounts()[1], "shared");
        assert_eq!(directory.client_id(), "peekbox");
        assert_eq!(
            directory.introspection_url(),
            "http://127.0.0.1:9/introspect"
        );
        assert_eq!(
            directory.client_secret_file().as_os_str(),
            "/tmp/peekbox-auth-secret"
        );
        let rendered = format!("{directory:?}");
        assert!(!rendered.contains("$argon2"));
    }

    #[test]
    fn rejects_bad_config_without_echo() {
        let marker = "marker-value-should-not-leak";
        let cases = [
            String::new(),
            "not toml".to_string(),
            sample("ftp://127.0.0.1/introspect"),
            sample("http://user:secret@127.0.0.1/introspect"),
            format!(
                "introspection_url = \"http://127.0.0.1/x\"\n\
                 client_id = \"peekbox\"\n\
                 client_secret_file = \"/tmp/s\"\n\
                 extra = \"{marker}\"\n\
                 \n\
                 [[users]]\n\
                 name = \"ada\"\n\
                 password_hash = \"x\"\n\
                 accounts = [\"ada\"]\n"
            ),
            "introspection_url = \"http://127.0.0.1/x\"\n\
             client_id = \"peekbox\"\n\
             client_secret_file = \"/tmp/s\"\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"x\"\n\
             accounts = [\"ada\"]\n\
             \n\
             [[users]]\n\
             name = \"ada\"\n\
             password_hash = \"y\"\n\
             accounts = [\"ada\"]\n"
                .to_string(),
        ];
        for case in cases {
            let error = Directory::from_toml(&case).expect_err("config should fail");
            assert_eq!(error, Error::config());
            assert!(!error.to_string().contains(marker));
            assert!(!format!("{error:?}").contains(marker));
        }
    }

    #[test]
    fn rejects_account_id_with_slash() {
        let plain = sample("http://127.0.0.1:9/introspect")
            .replace("accounts = [\"ada\", \"shared\"]", "accounts = [\"ab\"]");
        let directory = Directory::from_toml(&plain).expect("account ab should load");
        assert_eq!(directory.users()[0].accounts()[0], "ab");

        let slash = sample("http://127.0.0.1:9/introspect")
            .replace("accounts = [\"ada\", \"shared\"]", "accounts = [\"a/b\"]");
        let error = Directory::from_toml(&slash).expect_err("account a/b should fail");
        assert_eq!(error, Error::config());
    }

    #[test]
    fn hostile_toml_never_panics() {
        let samples: [&[u8]; 4] = [b"", b"\0\0", &[b'a'; 64], b"[[users]]\nname = \"\""];
        for sample in samples {
            let text = String::from_utf8_lossy(sample);
            let result = std::panic::catch_unwind(|| Directory::from_toml(&text));
            assert!(result.is_ok(), "parser panicked");
        }
    }
}
