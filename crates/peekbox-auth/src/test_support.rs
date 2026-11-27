//! Test fixtures. The argon2 hash is built here. No password is stored in the repo.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use argon2::password_hash::PasswordHasher;
use argon2::{Algorithm, Argon2, Params, Version};

use crate::config::Directory;

static TEMP: AtomicU64 = AtomicU64::new(0);

pub struct Fixture {
    pub directory: Directory,
    pub password: String,
    pub secret: String,
    file: TempFile,
}

impl Fixture {
    pub fn new(url: &str) -> Self {
        let mut fixture = Self::bare(url);
        fixture.write_secret();
        fixture
    }

    pub fn bare(url: &str) -> Self {
        let password = fresh_password("ada");
        let secret = fresh_secret();
        let file = TempFile::empty();
        let directory = directory_with_hash(
            &phc(&password),
            &phc(&fresh_password("bob")),
            url,
            file.path(),
        );
        Self {
            directory,
            password,
            secret,
            file,
        }
    }

    pub fn write_secret(&mut self) {
        let mut bytes = self.secret.as_bytes().to_vec();
        bytes.push(b'\n');
        std::fs::write(self.file.path(), bytes).expect("write secret");
    }
}

pub fn fresh_password(tag: &str) -> String {
    format!("pw-{tag}-{:x}", std::process::id())
}

pub fn fresh_secret() -> String {
    let n = TEMP.fetch_add(1, Ordering::Relaxed);
    format!("sec-{n:x}-{:x}", std::process::id())
}

pub fn phc(password: &str) -> String {
    let params = Params::new(8, 1, 1, None).expect("argon2 params");
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    argon
        .hash_password_with_salt(password.as_bytes(), b"testsalt")
        .expect("argon2 hash")
        .to_string()
}

pub fn directory_with_hash(
    ada: &str,
    bob: &str,
    url: &str,
    secret_file: impl AsRef<Path>,
) -> Directory {
    let path = secret_file.as_ref().display();
    let text = format!(
        "introspection_url = \"{url}\"\n\
         client_id = \"peekbox\"\n\
         client_secret_file = \"{path}\"\n\
         \n\
         [[users]]\n\
         name = \"ada\"\n\
         password_hash = \"{ada}\"\n\
         accounts = [\"ada\", \"shared\"]\n\
         \n\
         [[users]]\n\
         name = \"bob\"\n\
         password_hash = \"{bob}\"\n\
         accounts = [\"bob\"]\n"
    );
    Directory::from_toml(&text).expect("fixture config")
}

pub fn directory_at(url: &str, secret_file: &str) -> Directory {
    directory_with_hash(
        "not-a-phc-string",
        "not-a-phc-string",
        url,
        Path::new(secret_file),
    )
}

struct TempFile {
    path: PathBuf,
}

impl TempFile {
    fn empty() -> Self {
        let n = TEMP.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("peekbox-auth-{}-{n}", std::process::id()));
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
