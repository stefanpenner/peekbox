//! SASL LOGIN. The server sends a username challenge, then a password challenge.

use crate::config::{Directory, User};
use crate::error::Error;

/// First SASL `LOGIN` challenge.
pub const LOGIN_USER_CHALLENGE: &str = "Username:";

/// Second SASL `LOGIN` challenge.
pub const LOGIN_PASSWORD_CHALLENGE: &str = "Password:";

const MAX_FIELD: usize = 255;
const MAX_PASSWORD: usize = 1024;

/// Read the username response.
///
/// # Errors
///
/// [`Error::denied`] when the response is empty, too long, or not `UTF-8`.
pub fn login_username(response: &[u8]) -> Result<&'static str, Error> {
    if !field_ok(response) {
        return Err(Error::denied());
    }
    Ok(LOGIN_PASSWORD_CHALLENGE)
}

impl Directory {
    /// Read the password response and check it.
    ///
    /// A bad user and a bad password return the same error.
    ///
    /// # Errors
    ///
    /// [`Error::denied`] when the user is missing or the password does not match.
    pub fn login_password(&self, username: &[u8], password: &[u8]) -> Result<&User, Error> {
        if !field_ok(username) || password.is_empty() || password.len() > MAX_PASSWORD {
            return Err(Error::denied());
        }
        let username = std::str::from_utf8(username).map_err(|_| Error::denied())?;
        let password = std::str::from_utf8(password).map_err(|_| Error::denied())?;
        self.login(username, password)
    }
}

fn field_ok(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_FIELD
        && !bytes.contains(&0)
        && std::str::from_utf8(bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::{login_username, LOGIN_PASSWORD_CHALLENGE, LOGIN_USER_CHALLENGE};
    use crate::error::Error;
    use crate::test_support::Fixture;

    #[test]
    fn login_exchange_accepts_the_password() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        assert_eq!(LOGIN_USER_CHALLENGE, "Username:");
        assert_eq!(
            login_username(b"ada").expect("user step"),
            LOGIN_PASSWORD_CHALLENGE
        );
        let user = fixture
            .directory
            .login_password(b"ada", fixture.password.as_bytes())
            .expect("password step");
        assert_eq!(user.name(), "ada");
    }

    #[test]
    fn login_bad_user_and_bad_password_match() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let bad_user = fixture
            .directory
            .login_password(b"nobody", fixture.password.as_bytes())
            .expect_err("user");
        let bad_password = fixture
            .directory
            .login_password(b"ada", b"not-the-password")
            .expect_err("password");
        assert_eq!(bad_user, bad_password);
        assert_eq!(bad_user, Error::denied());
        assert!(!format!("{bad_password}{bad_password:?}").contains("not-the-password"));
        assert!(!format!("{bad_user:?}").contains(&fixture.password));
    }

    #[test]
    fn login_hostile_never_panics() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let samples: &[&[u8]] = &[b"", b"\0ada", b"\xff", &[b'a'; 400], b"ada\0"];
        for sample in samples {
            let user_step = std::panic::catch_unwind(|| login_username(sample));
            assert!(user_step.is_ok(), "username step panicked");
            assert!(user_step.expect("unwind").is_err());
            let password_step =
                std::panic::catch_unwind(|| fixture.directory.login_password(sample, sample));
            assert!(password_step.is_ok(), "password step panicked");
            assert!(password_step.expect("unwind").is_err());
        }
    }
}
