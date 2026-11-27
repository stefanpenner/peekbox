//! Password check against an argon2 PHC string.

use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::PasswordVerifier;
use argon2::{Algorithm, Argon2, Params, Version};

use crate::config::{Directory, User};
use crate::error::Error;

/// 64 MiB covers the OWASP login profile and rejects a multi-gigabyte PHC string.
const MAX_M_KIB: u32 = 65_536;
const MAX_T: u32 = 4;
const MAX_P: u32 = 4;
const MAX_PASSWORD: usize = 1024;

impl Directory {
    /// Check `username` and `password` against the stored argon2 PHC string.
    ///
    /// A missing user and a wrong password return [`Error::denied`].
    ///
    /// # Errors
    ///
    /// [`Error::denied`] when the user is missing or the password does not match.
    pub fn login(&self, username: &str, password: &str) -> Result<&User, Error> {
        if username.len() > 255 || password.len() > MAX_PASSWORD {
            return Err(Error::denied());
        }
        let Some(user) = self.user(username) else {
            // Unknown user still runs argon2 so the cost matches a bad password.
            if let Some(first) = self.first() {
                let _matched = password_matches(first.password_hash(), password);
            }
            return Err(Error::denied());
        };
        if password_matches(user.password_hash(), password) {
            Ok(user)
        } else {
            Err(Error::denied())
        }
    }
}

fn password_matches(hash: &str, password: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    let Ok(params) = Params::try_from(&parsed) else {
        return false;
    };
    if params.m_cost() > MAX_M_KIB || params.t_cost() > MAX_T || params.p_cost() > MAX_P {
        return false;
    }
    let Some(algorithm) = algorithm_of(parsed.algorithm.as_str()) else {
        return false;
    };
    let Some(version) = version_of(parsed.version) else {
        return false;
    };
    let ctx = Argon2::new(algorithm, version, params);
    ctx.verify_password(password.as_bytes(), &parsed).is_ok()
}

fn algorithm_of(name: &str) -> Option<Algorithm> {
    match name {
        "argon2id" => Some(Algorithm::Argon2id),
        "argon2i" => Some(Algorithm::Argon2i),
        "argon2d" => Some(Algorithm::Argon2d),
        _ => None,
    }
}

fn version_of(version: Option<u32>) -> Option<Version> {
    match version {
        Some(0x13) | None => Some(Version::V0x13),
        Some(0x10) => Some(Version::V0x10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::error::Error;
    use crate::test_support::{directory_with_hash, fresh_password, phc, Fixture};

    #[test]
    fn correct_password_returns_the_user() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let user = fixture
            .directory
            .login("ada", &fixture.password)
            .expect("password should match");
        assert_eq!(user.name(), "ada");
        assert_eq!(user.accounts()[0], "ada");
        assert_eq!(user.accounts()[1], "shared");
    }

    #[test]
    fn bad_user_and_bad_password_are_the_same_error() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let bad_user = fixture
            .directory
            .login("nobody", &fixture.password)
            .expect_err("missing user");
        let bad_password = fixture
            .directory
            .login("ada", "wrong-password")
            .expect_err("wrong password");
        assert_eq!(bad_user, bad_password);
        assert_eq!(bad_user, Error::denied());
        assert!(!bad_user.to_string().contains(&fixture.password));
        assert!(!format!("{bad_user:?}").contains(&fixture.password));
        assert!(!format!("{bad_password:?}").contains("wrong-password"));
        let rendered = format!("{:?}", fixture.directory);
        assert!(!rendered.contains(&fixture.password));
        assert!(!rendered.contains("$argon2"));
    }

    #[test]
    fn other_users_password_does_not_match() {
        let ada = fresh_password("ada");
        let bob = fresh_password("bob");
        let directory = directory_with_hash(
            &phc(&ada),
            &phc(&bob),
            "http://127.0.0.1:9/introspect",
            "/tmp/peekbox-auth-secret",
        );
        assert!(directory.login("bob", &ada).is_err());
        assert_eq!(directory.login("bob", &bob).expect("bob").name(), "bob");
        assert!(directory.login("nobody", &ada).is_err());
    }

    #[test]
    fn huge_memory_parameter_is_denied() {
        let password = fresh_password("huge");
        let real = phc(&password);
        let huge = real.replacen("m=8,", "m=4000000,", 1);
        assert!(
            huge.contains("m=4000000"),
            "the PHC memory parameter was not raised"
        );
        let directory = directory_with_hash(
            &huge,
            &huge,
            "http://127.0.0.1:9/introspect",
            "/tmp/peekbox-auth-secret",
        );
        let started = std::time::Instant::now();
        let error = directory.login("ada", &password).expect_err("huge m");
        assert_eq!(error, Error::denied());
        assert!(started.elapsed() < std::time::Duration::from_millis(500));
    }
}
