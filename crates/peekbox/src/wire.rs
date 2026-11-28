//! Pre-auth IMAP lines. The same codec path as the session crate.

use base64ct::{Base64, Encoding};
use imap_codec::encode::Encoder;
use imap_codec::imap_types::auth::AuthMechanism;
use imap_codec::imap_types::core::Tag;
use imap_codec::imap_types::response::Capability;
use imap_codec::imap_types::response::{Code, Data, Greeting, Response, Status};
use imap_codec::{GreetingCodec, ResponseCodec};
use peekbox_imap::reject::is_write;

pub(crate) fn greeting(plain: bool) -> Vec<u8> {
    let code = Code::capability(caps(plain)).ok();
    match Greeting::ok(code, "peekbox ready") {
        Ok(greeting) => GreetingCodec::new().encode(&greeting).dump(),
        Err(_) => b"* OK peekbox ready\r\n".to_vec(),
    }
}

pub(crate) fn capability(tag: &Tag<'_>, plain: bool) -> Vec<u8> {
    match Data::capability(caps(plain)) {
        Ok(data) => {
            let mut out = encode(&Response::Data(data));
            out.extend(ok(tag, None, "capability"));
            out
        }
        Err(_) => bad(tag, "capability"),
    }
}

pub(crate) fn login_ok(tag: &Tag<'_>) -> Vec<u8> {
    let code = Code::capability(authed_caps()).ok();
    ok(tag, code, "login")
}

pub(crate) fn ok(tag: &Tag<'_>, code: Option<Code<'_>>, text: &str) -> Vec<u8> {
    status(Status::ok(Some(tag.clone()), code, text), tag, "OK", text)
}

pub(crate) fn no(tag: &Tag<'_>, code: Option<Code<'_>>, text: &str) -> Vec<u8> {
    status(Status::no(Some(tag.clone()), code, text), tag, "NO", text)
}

pub(crate) fn bad(tag: &Tag<'_>, text: &str) -> Vec<u8> {
    status(Status::bad(Some(tag.clone()), None, text), tag, "BAD", text)
}

pub(crate) fn untagged_bad(text: &str) -> Vec<u8> {
    match Status::bad(None, None, text) {
        Ok(status) => encode(&Response::Status(status)),
        Err(_) => b"* BAD command unknown\r\n".to_vec(),
    }
}

pub(crate) fn bye() -> Vec<u8> {
    match Status::bye(None, "bye") {
        Ok(status) => encode(&Response::Status(status)),
        Err(_) => b"* BYE bye\r\n".to_vec(),
    }
}

pub(crate) fn continue_empty() -> Vec<u8> {
    b"+ \r\n".to_vec()
}

pub(crate) fn continue_text(text: &str) -> Vec<u8> {
    let encoded = Base64::encode_string(text.as_bytes());
    format!("+ {encoded}\r\n").into_bytes()
}

pub(crate) fn reply_unknown(line: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(line);
    let mut parts = text.split_whitespace();
    let Some(token) = parts.next() else {
        return untagged_bad("command unknown");
    };
    let rest = parts.collect::<Vec<_>>().join(" ");
    let Ok(tag) = Tag::try_from(token.to_string()) else {
        return untagged_bad("command unknown");
    };
    if is_write(&rest) {
        return no(&tag, Some(Code::ReadOnly), "read-only");
    }
    bad(&tag, "command unknown")
}

pub(crate) fn owned_tag(tag: &str) -> Option<Tag<'static>> {
    Tag::try_from(tag.to_string()).ok()
}

fn status<E>(built: Result<Status<'_>, E>, tag: &Tag<'_>, kind: &str, text: &str) -> Vec<u8> {
    match built {
        Ok(status) => encode(&Response::Status(status)),
        Err(_) => format!("{} {kind} {text}\r\n", tag.as_ref()).into_bytes(),
    }
}

fn encode(response: &Response<'_>) -> Vec<u8> {
    ResponseCodec::new().encode(response).dump()
}

fn caps(plain: bool) -> Vec<Capability<'static>> {
    let mut caps = authed_caps();
    if plain {
        caps.push(Capability::LoginDisabled);
    } else {
        caps.push(Capability::Auth(AuthMechanism::Plain));
        caps.push(Capability::Auth(AuthMechanism::Login));
        caps.push(Capability::Auth(AuthMechanism::OAuthBearer));
        caps.push(Capability::Auth(AuthMechanism::XOAuth2));
    }
    caps
}

fn authed_caps() -> Vec<Capability<'static>> {
    vec![
        Capability::Imap4Rev1,
        Capability::Idle,
        Capability::Unselect,
        Capability::Namespace,
        Capability::Id,
    ]
}
