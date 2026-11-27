//! SASL PLAIN. The message is `authzid NUL authcid NUL password`.
//! An empty authzid is the normal IMAP case.

use crate::config::{Directory, User};
use crate::error::Error;
use crate::secret::Secret;

const MAX_MESSAGE: usize = 16 * 1024;

pub(crate) struct Plain {
    user: String,
    password: Secret,
}

pub(crate) fn parse(message: &[u8]) -> Result<Plain, Error> {
    if message.len() > MAX_MESSAGE {
        return Err(Error::denied());
    }
    let mut parts = message.split(|byte| *byte == 0);
    let authorization = parts.next().ok_or_else(Error::denied)?;
    let identity = parts.next().ok_or_else(Error::denied)?;
    let password = parts.next().ok_or_else(Error::denied)?;
    if parts.next().is_some() || identity.is_empty() || password.is_empty() {
        return Err(Error::denied());
    }
    if !authorization.is_empty() && authorization != identity {
        return Err(Error::denied());
    }
    let user = std::str::from_utf8(identity).map_err(|_| Error::denied())?;
    let password = std::str::from_utf8(password).map_err(|_| Error::denied())?;
    Ok(Plain {
        user: user.to_string(),
        password: Secret::new(password.to_string()),
    })
}

impl Directory {
    /// Check a SASL `PLAIN` message.
    ///
    /// # Errors
    ///
    /// [`Error::denied`] when the message, the user, or the password is not valid.
    pub fn plain(&self, message: &[u8]) -> Result<&User, Error> {
        let parsed = parse(message)?;
        self.login(&parsed.user, parsed.password.as_str())
    }
}

#[cfg(test)]
mod tests {
    use crate::test_support::Fixture;

    fn message(user: &str, password: &str) -> Vec<u8> {
        let mut bytes = vec![0];
        bytes.extend(user.as_bytes());
        bytes.push(0);
        bytes.extend(password.as_bytes());
        bytes
    }

    #[test]
    fn plain_accepts_the_password() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let user = fixture
            .directory
            .plain(&message("ada", &fixture.password))
            .expect("plain");
        assert_eq!(user.name(), "ada");
        let same = message("ada", &fixture.password);
        let mut with_zid = b"ada".to_vec();
        with_zid.push(0);
        with_zid.extend(same.iter().skip(1));
        assert_eq!(
            fixture.directory.plain(&with_zid).expect("zid").name(),
            "ada"
        );
    }

    #[test]
    fn plain_bad_user_and_bad_password_match() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let bad_user = fixture
            .directory
            .plain(&message("nobody", &fixture.password))
            .expect_err("user");
        let bad_password = fixture
            .directory
            .plain(&message("ada", "not-the-password"))
            .expect_err("password");
        assert_eq!(bad_user, bad_password);
        assert!(!bad_password.to_string().contains("not-the-password"));
        assert!(!format!("{bad_password:?}").contains(&fixture.password));
    }

    #[test]
    fn plain_hostile_never_panics() {
        let fixture = Fixture::new("http://127.0.0.1:9/introspect");
        let mut huge = vec![0_u8; 20_000];
        huge[1] = b'a';
        let samples: Vec<&[u8]> = vec![
            b"",
            b"\0",
            b"\0\0",
            b"\0\0\0",
            b"ada\0secret",
            b"other\0ada\0secret",
            b"\xff\0\xff\0\xff",
            b"\0ada\0",
            huge.as_slice(),
        ];
        for sample in samples {
            let result = std::panic::catch_unwind(|| fixture.directory.plain(sample));
            assert!(result.is_ok(), "parser panicked");
            assert!(result.expect("unwind").is_err());
        }
    }
}
