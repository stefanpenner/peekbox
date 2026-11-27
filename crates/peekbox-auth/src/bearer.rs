//! `OAUTHBEARER` and `XOAUTH2`. The bearer token is introspected.
//! Success is `active: true` and a subject equal to the IMAP user.

use zeroize::Zeroize;

use crate::config::{Directory, User};
use crate::error::Error;
use crate::introspect::{post, read_secret, subject};
use crate::secret::Secret;

const MAX_MESSAGE: usize = 16 * 1024;
const SEP: u8 = 0x01;

struct Claim {
    user: Option<String>,
    token: Secret,
}

impl Directory {
    /// Check an `OAUTHBEARER` message.
    ///
    /// # Errors
    ///
    /// [`Error::denied`] when the message or the token is not valid.
    /// [`Error::secret_file`] when the client secret file is not usable.
    pub fn oauthbearer(&self, message: &[u8]) -> Result<&User, Error> {
        let claim = oauth_claim(message)?;
        self.accept(&claim)
    }

    /// Check an `XOAUTH2` message.
    ///
    /// # Errors
    ///
    /// [`Error::denied`] when the message or the token is not valid.
    /// [`Error::secret_file`] when the client secret file is not usable.
    pub fn xoauth2(&self, message: &[u8]) -> Result<&User, Error> {
        let claim = xoauth_claim(message)?;
        self.accept(&claim)
    }

    fn accept(&self, claim: &Claim) -> Result<&User, Error> {
        let secret = read_secret(self.client_secret_file())?;
        let mut body = post(
            self.introspection_url(),
            self.client_id(),
            secret.as_str(),
            claim.token.as_str(),
        )?;
        let found = subject(&body);
        body.zeroize();
        let Some(sub) = found else {
            return Err(Error::denied());
        };
        if claim.user.as_ref().is_some_and(|user| user != &sub) {
            return Err(Error::denied());
        }
        self.user(&sub).ok_or_else(Error::denied)
    }
}

fn oauth_claim(message: &[u8]) -> Result<Claim, Error> {
    if message.len() > MAX_MESSAGE {
        return Err(Error::denied());
    }
    let split_at = message
        .iter()
        .position(|byte| *byte == SEP)
        .ok_or_else(Error::denied)?;
    let header = std::str::from_utf8(&message[..split_at]).map_err(|_| Error::denied())?;
    let user = oauth_user(header)?;
    let token = auth_token(&message[split_at + 1..])?;
    Ok(Claim {
        user,
        token: Secret::new(token),
    })
}

fn oauth_user(header: &str) -> Result<Option<String>, Error> {
    let mut parts = header.split(',');
    let flag = parts.next().ok_or_else(Error::denied)?;
    let authzid = parts.next().ok_or_else(Error::denied)?;
    let tail = parts.next().ok_or_else(Error::denied)?;
    if parts.next().is_some() || !tail.is_empty() || (flag != "n" && flag != "y") {
        return Err(Error::denied());
    }
    if authzid.is_empty() {
        return Ok(None);
    }
    let name = authzid.strip_prefix("a=").ok_or_else(Error::denied)?;
    let name = decode_saslname(name)?;
    if name.is_empty() {
        return Err(Error::denied());
    }
    Ok(Some(name))
}

fn xoauth_claim(message: &[u8]) -> Result<Claim, Error> {
    if message.is_empty() || message.len() > MAX_MESSAGE {
        return Err(Error::denied());
    }
    let user = field(message, b"user=")?;
    let token = auth_token(message)?;
    Ok(Claim {
        user: Some(user),
        token: Secret::new(token),
    })
}

fn auth_token(message: &[u8]) -> Result<String, Error> {
    for part in fields(message) {
        if let Some(value) = part.strip_prefix(b"auth=") {
            return bearer_token(value);
        }
    }
    Err(Error::denied())
}

fn field(message: &[u8], prefix: &[u8]) -> Result<String, Error> {
    for part in fields(message) {
        if let Some(value) = part.strip_prefix(prefix) {
            let text = std::str::from_utf8(value).map_err(|_| Error::denied())?;
            if text.is_empty() {
                return Err(Error::denied());
            }
            return Ok(text.to_string());
        }
    }
    Err(Error::denied())
}

fn fields(message: &[u8]) -> impl Iterator<Item = &[u8]> {
    message
        .split(|byte| *byte == SEP)
        .filter(|part| !part.is_empty())
}

fn bearer_token(value: &[u8]) -> Result<String, Error> {
    let value = std::str::from_utf8(value).map_err(|_| Error::denied())?;
    let Some((scheme, token)) = value.split_once(' ') else {
        return Err(Error::denied());
    };
    if !scheme.eq_ignore_ascii_case("bearer")
        || token.is_empty()
        || token
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte < 0x20 || byte == 0x7f)
    {
        return Err(Error::denied());
    }
    Ok(token.to_string())
}

fn decode_saslname(name: &str) -> Result<String, Error> {
    let bytes = name.as_bytes();
    let mut out = String::with_capacity(name.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'=' {
            let coded = bytes.get(index..index + 3).ok_or_else(Error::denied)?;
            if coded == b"=2C" {
                out.push(',');
            } else if coded == b"=3D" {
                out.push('=');
            } else {
                return Err(Error::denied());
            }
            index += 3;
            continue;
        }
        if !byte.is_ascii() || byte < 0x20 || byte == 0x7f || byte == b',' {
            return Err(Error::denied());
        }
        out.push(char::from(byte));
        index += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::decode_saslname;
    use crate::error::Error;
    use crate::introspect::basic_token;
    use crate::introspect::fake::Fake;
    use crate::test_support::{directory_at, Fixture};

    fn oauth(user: Option<&str>, token: &str) -> Vec<u8> {
        let mut message = b"n,".to_vec();
        if let Some(user) = user {
            message.extend_from_slice(b"a=");
            message.extend_from_slice(user.as_bytes());
        }
        message.push(b',');
        message.push(1);
        message.extend_from_slice(b"auth=Bearer ");
        message.extend_from_slice(token.as_bytes());
        message.push(1);
        message.push(1);
        message
    }

    fn xoauth(user: &str, token: &str) -> Vec<u8> {
        format!("user={user}\u{1}auth=Bearer {token}\u{1}\u{1}").into_bytes()
    }

    #[test]
    fn oauthbearer_accepts_an_active_subject() {
        let token = format!("a+b/c={:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada","username":"ada"}"#);
        let fixture = Fixture::new(&fake.url);
        let user = fixture
            .directory
            .oauthbearer(&oauth(Some("ada"), &token))
            .expect("oauthbearer");
        assert_eq!(user.name(), "ada");
        assert_eq!(user.accounts()[1], "shared");
        let request = request_text(&fake);
        assert!(request.starts_with("POST /introspect HTTP/1.1"));
        let basic = format!("Basic {}", basic_token("peekbox", &fixture.secret));
        assert_eq!(
            header_value(&request, "authorization"),
            Some(basic.as_str())
        );
        assert!(request.contains("token=a%2Bb%2Fc%3D"));
        assert!(!request.to_ascii_lowercase().contains("authelia"));
        assert!(!request.contains(&fixture.password));
    }

    #[test]
    fn xoauth2_accepts_an_active_subject() {
        let token = format!("tok-{:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada"}"#);
        let fixture = Fixture::new(&fake.url);
        let user = fixture
            .directory
            .xoauth2(&xoauth("ada", &token))
            .expect("xoauth2");
        assert_eq!(user.name(), "ada");
        let request = request_text(&fake);
        assert!(request.contains(&format!("token={token}")));
        assert_eq!(
            header_value(&request, "content-type"),
            Some("application/x-www-form-urlencoded")
        );
    }

    #[test]
    fn inactive_token_matches_a_bad_password() {
        let token = format!("tok-{:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":false}"#);
        let fixture = Fixture::new(&fake.url);
        let inactive = fixture
            .directory
            .oauthbearer(&oauth(Some("ada"), &token))
            .expect_err("inactive");
        let bad_password = fixture
            .directory
            .login("ada", "not-the-password")
            .expect_err("password");
        assert_eq!(inactive, bad_password);
        let rendered = format!("{inactive}{inactive:?}");
        assert!(!rendered.contains(&token));
        assert!(!rendered.contains(&fixture.secret));
        assert!(!rendered.contains(&fixture.password));
    }

    #[test]
    fn subject_must_equal_the_claimed_user() {
        let token = format!("tok-{:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada"}"#);
        let fixture = Fixture::new(&fake.url);
        let mismatch = fixture
            .directory
            .xoauth2(&xoauth("bob", &token))
            .expect_err("mismatch");
        assert_eq!(mismatch, Error::denied());
        assert!(!format!("{mismatch:?}").contains(&token));
    }

    #[test]
    fn missing_authzid_uses_the_subject() {
        let token = format!("tok-{:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada"}"#);
        let fixture = Fixture::new(&fake.url);
        let user = fixture
            .directory
            .oauthbearer(&oauth(None, &token))
            .expect("subject is the user");
        assert_eq!(user.name(), "ada");
    }

    #[test]
    fn other_results_are_denied() {
        let token = format!("tok-{:x}", std::process::id());
        let cases = [
            (401_u16, r#"{"active":true,"sub":"ada"}"#),
            (200, "not-json"),
            (200, r#"{"active":true,"sub":"other"}"#),
            (200, r#"{"active":true}"#),
        ];
        for (status, body) in cases {
            let fake = Fake::spawn(status, body);
            let fixture = Fixture::new(&fake.url);
            let error = fixture
                .directory
                .oauthbearer(&oauth(Some("ada"), &token))
                .expect_err("denied");
            assert_eq!(error, Error::denied());
            assert!(!format!("{error:?}").contains(&token));
        }
    }

    #[test]
    fn channel_binding_does_not_read_the_secret() {
        let fixture = Fixture::new("http://127.0.0.1:1/introspect");
        std::fs::remove_file(fixture.directory.client_secret_file()).expect("remove secret");
        let message = b"p=tls-unique,a=ada,\x01auth=Bearer hidden-token\x01\x01";
        let error = fixture.directory.oauthbearer(message).expect_err("cb");
        assert_eq!(error, Error::denied());
        assert!(!format!("{error}{error:?}").contains("hidden-token"));
    }

    #[test]
    fn secret_is_read_from_the_file_at_check_time() {
        let token = format!("tok-{:x}", std::process::id());
        let fake = Fake::spawn(200, r#"{"active":true,"sub":"ada"}"#);
        let mut fixture = Fixture::bare(&fake.url);
        let missing = fixture
            .directory
            .oauthbearer(&oauth(Some("ada"), &token))
            .expect_err("file missing");
        assert_eq!(missing, Error::secret_file());
        assert!(!format!("{missing:?}").contains(&fixture.secret));
        fixture.write_secret();
        let user = fixture
            .directory
            .oauthbearer(&oauth(Some("ada"), &token))
            .expect("secret now present");
        assert_eq!(user.name(), "ada");
        let request = request_text(&fake);
        let basic = format!("Basic {}", basic_token("peekbox", &fixture.secret));
        assert_eq!(
            header_value(&request, "authorization"),
            Some(basic.as_str())
        );
    }

    fn request_text(fake: &Fake) -> String {
        let bytes = fake.request();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn header_value<'a>(request: &'a str, name: &str) -> Option<&'a str> {
        request.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then_some(value.trim())
        })
    }

    #[test]
    fn saslname_decodes_comma_and_equals() {
        assert_eq!(decode_saslname("ada=2Cbob").expect("comma"), "ada,bob");
        assert_eq!(decode_saslname("a=3Db").expect("equals"), "a=b");
        assert!(decode_saslname("a=2c").is_err());
    }

    #[test]
    fn bearer_hostile_never_panics() {
        let directory = directory_at("http://127.0.0.1:9/introspect", "/no/such/secret");
        let mut huge = vec![b'n'; 20_000];
        huge.push(1);
        let samples: Vec<&[u8]> = vec![
            b"",
            b"n,",
            b"n,a=ada,",
            b"\xff\xfe",
            b"user=\x01auth=Basic nope\x01\x01",
            b"user=ada\x01auth=Bearer \x01\x01",
            b"user=ada\x01auth=bearer\x01\x01",
            huge.as_slice(),
        ];
        for sample in samples {
            let oauth = std::panic::catch_unwind(|| directory.oauthbearer(sample));
            assert!(oauth.is_ok(), "oauthbearer panicked");
            assert!(oauth.expect("unwind").is_err());
            let xoauth = std::panic::catch_unwind(|| directory.xoauth2(sample));
            assert!(xoauth.is_ok(), "xoauth2 panicked");
            assert!(xoauth.expect("unwind").is_err());
        }
    }
}
