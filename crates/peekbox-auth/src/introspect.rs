//! Authelia token introspection. RFC 7662, client secret from a file.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use base64ct::{Base64, Encoding};
use serde::Deserialize;
use zeroize::Zeroize;

use crate::error::Error;
use crate::secret::Secret;

const MAX_SECRET: usize = 1024;
const MAX_BODY: usize = 65_536;
const TIMEOUT: Duration = Duration::from_secs(5);

/// Read the client secret from `path`. A trailing newline is removed.
///
/// # Errors
///
/// [`Error::secret_file`] when the file is missing, empty, huge, or not `UTF-8`.
pub(crate) fn read_secret(path: &Path) -> Result<Secret, Error> {
    let file = std::fs::File::open(path).map_err(|_| Error::secret_file())?;
    let mut limited = file.take(1025);
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|_| Error::secret_file())?;
    if bytes.len() > MAX_SECRET {
        bytes.zeroize();
        return Err(Error::secret_file());
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(err) => {
            let mut owned = err.into_bytes();
            owned.zeroize();
            return Err(Error::secret_file());
        }
    };
    if text.is_empty() || text.bytes().any(|byte| byte < 0x20 || byte == 0x7f) {
        let mut text = text;
        text.zeroize();
        return Err(Error::secret_file());
    }
    Ok(Secret::new(text))
}

/// `POST` the token. The error does not include the token or the secret.
///
/// # Errors
///
/// [`Error::denied`] when the HTTP call fails or the status is not 200.
pub(crate) fn post(
    url: &str,
    client_id: &str,
    secret: &str,
    token: &str,
) -> Result<Vec<u8>, Error> {
    let form = form_body(token);
    let mut encoded = basic_token(client_id, secret);
    let result = send(url, &encoded, form.as_str());
    encoded.zeroize();
    result
}

/// Return the subject when `active` is true.
#[must_use]
pub(crate) fn subject(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX_BODY {
        return None;
    }
    let body: Body = serde_json::from_slice(bytes).ok()?;
    if !body.active {
        return None;
    }
    let sub = body.sub?;
    if sub.is_empty() || sub.len() > 255 || sub.bytes().any(|byte| byte < 0x20 || byte == 0x7f) {
        return None;
    }
    Some(sub)
}

pub(crate) fn basic_token(client_id: &str, secret: &str) -> String {
    let mut raw = String::with_capacity(client_id.len() + secret.len() + 1);
    raw.push_str(client_id);
    raw.push(':');
    raw.push_str(secret);
    let encoded = Base64::encode_string(raw.as_bytes());
    raw.zeroize();
    encoded
}

fn form_body(token: &str) -> Secret {
    let mut out = String::from("token=");
    for byte in token.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(char::from(byte));
            }
            _ => {
                const HEX: &[u8; 16] = b"0123456789ABCDEF";
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    Secret::new(out)
}

fn send(url: &str, basic: &str, form: &str) -> Result<Vec<u8>, Error> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(Error::denied());
    }
    // Do not follow a redirect. That would send the token to another host.
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(2)))
        .max_redirects(0)
        .http_status_as_error(false)
        .build();
    let agent: ureq::Agent = config.into();
    let mut authorization = format!("Basic {basic}");
    let sent = agent
        .post(url)
        .header("Authorization", &authorization)
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes());
    authorization.zeroize();
    let mut response = sent.map_err(|_| Error::denied())?;
    if response.status().as_u16() != 200 {
        return Err(Error::denied());
    }
    let mut reader = response.body_mut().as_reader().take(65_537);
    let mut body = Vec::new();
    reader.read_to_end(&mut body).map_err(|_| Error::denied())?;
    if body.len() > MAX_BODY {
        body.zeroize();
        return Err(Error::denied());
    }
    Ok(body)
}

#[derive(Deserialize)]
struct Body {
    active: bool,
    #[serde(default)]
    sub: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{basic_token, subject};
    use crate::error::Error;

    #[test]
    fn subject_requires_active_and_sub() {
        assert_eq!(
            subject(br#"{"active":true,"sub":"ada","extra":1}"#).as_deref(),
            Some("ada")
        );
        assert_eq!(subject(br#"{"active":false,"sub":"ada"}"#), None);
        assert_eq!(subject(br#"{"active":true}"#), None);
        assert_eq!(subject(br#"{"active":"true","sub":"ada"}"#), None);
        assert_eq!(subject(b"not-json"), None);
    }

    #[test]
    fn basic_token_does_not_debug_as_the_secret() {
        let encoded = basic_token("peekbox", "sec-value");
        assert_eq!(encoded, "cGVla2JveDpzZWMtdmFsdWU=");
        let error = Error::secret_file();
        assert!(!error.to_string().contains("sec-value"));
        assert!(!format!("{error:?}").contains("sec-value"));
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    pub(crate) struct Fake {
        pub url: String,
        request: Arc<Mutex<Vec<u8>>>,
        join: Option<JoinHandle<()>>,
    }

    impl Fake {
        pub(crate) fn spawn(status: u16, body: &'static str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            let address = listener.local_addr().expect("addr");
            let request = Arc::new(Mutex::new(Vec::new()));
            let captured = Arc::clone(&request);
            let join = thread::spawn(move || {
                let _ = listener.set_nonblocking(false);
                let Ok((mut socket, _)) = listener.accept() else {
                    return;
                };
                let _ = socket.set_read_timeout(Some(Duration::from_secs(2)));
                let mut got = Vec::new();
                let mut buf = [0_u8; 2048];
                loop {
                    match socket.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(size) => {
                            got.extend_from_slice(&buf[..size]);
                            if complete(&got) || got.len() > 65_536 {
                                break;
                            }
                        }
                    }
                }
                let ready = complete(&got);
                if let Ok(mut guard) = captured.lock() {
                    *guard = got;
                }
                // Reply only after the body is in hand. A short reply followed by
                // close sends a RST when the POST body is still unread.
                if ready {
                    let header = format!(
                        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(header.as_bytes());
                    let _ = socket.write_all(body.as_bytes());
                    let _ = socket.flush();
                }
            });
            Self {
                url: format!("http://{address}/introspect"),
                request,
                join: Some(join),
            }
        }

        pub(crate) fn request(&self) -> Vec<u8> {
            self.request.lock().expect("request").clone()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    fn complete(buf: &[u8]) -> bool {
        let Some(split) = buf.windows(4).position(|window| window == b"\r\n\r\n") else {
            return false;
        };
        let head = &buf[..split];
        let body = &buf[split + 4..];
        let Some(length) = content_length(head) else {
            return false;
        };
        body.len() >= length
    }

    fn content_length(head: &[u8]) -> Option<usize> {
        for line in head.split(|byte| *byte == b'\n') {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let Some(colon) = line.iter().position(|byte| *byte == b':') else {
                continue;
            };
            let (name, rest) = line.split_at(colon);
            if !name.eq_ignore_ascii_case(b"content-length") {
                continue;
            }
            let value = rest[1..].trim_ascii();
            return std::str::from_utf8(value).ok()?.parse().ok();
        }
        None
    }

    #[test]
    fn request_waits_for_the_body() {
        let head = b"POST /introspect HTTP/1.1\r\ncontent-length: 11\r\nhost: 127.0.0.1\r\n\r\n";
        assert!(!complete(head));
        let mut partial = head.to_vec();
        partial.extend_from_slice(b"token=");
        assert!(!complete(&partial));
        let mut full = head.to_vec();
        full.extend_from_slice(b"token=short");
        assert!(complete(&full));
    }
}
