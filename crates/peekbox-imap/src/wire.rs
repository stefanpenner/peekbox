//! Encode IMAP responses. A failed build uses a fixed line.

use imap_codec::encode::Encoder;
use imap_codec::imap_types::core::Tag;
use imap_codec::imap_types::response::{
    Code, CommandContinuationRequest, Data, Greeting, Response, Status,
};
use imap_codec::{GreetingCodec, ResponseCodec};

use crate::reject::is_write;

pub(crate) fn greeting(code: Option<Code<'static>>) -> Vec<u8> {
    match Greeting::ok(code, "peekbox ready") {
        Ok(greeting) => GreetingCodec::new().encode(&greeting).dump(),
        Err(_) => b"* OK peekbox ready\r\n".to_vec(),
    }
}

pub(crate) fn ok(tag: &Tag<'_>, code: Option<Code<'_>>, text: &str) -> Vec<u8> {
    status(Status::ok(Some(tag.clone()), code, text), b"* OK ok\r\n")
}

pub(crate) fn no(tag: &Tag<'_>, code: Option<Code<'_>>, text: &str) -> Vec<u8> {
    status(Status::no(Some(tag.clone()), code, text), b"* NO no\r\n")
}

pub(crate) fn bad(tag: &Tag<'_>, text: &str) -> Vec<u8> {
    status(
        Status::bad(Some(tag.clone()), None, text),
        b"* BAD command unknown\r\n",
    )
}

pub(crate) fn untagged_ok(code: Option<Code<'_>>, text: &str) -> Vec<u8> {
    status(Status::ok(None, code, text), b"* OK ok\r\n")
}

pub(crate) fn untagged_no(text: &str) -> Vec<u8> {
    status(Status::no(None, None, text), b"* NO no\r\n")
}

pub(crate) fn untagged_bad(text: &str) -> Vec<u8> {
    status(Status::bad(None, None, text), b"* BAD command unknown\r\n")
}

pub(crate) fn bye() -> Vec<u8> {
    status(Status::bye(None, "bye"), b"* BYE bye\r\n")
}

pub(crate) fn idling() -> Vec<u8> {
    match CommandContinuationRequest::basic(None, "idling") {
        Ok(request) => encode(&Response::CommandContinuationRequest(request)),
        Err(_) => b"+ idling\r\n".to_vec(),
    }
}

pub(crate) fn data_line(data: Data<'_>) -> Vec<u8> {
    encode(&Response::Data(data))
}

/// Reply to one command line that this server does not run.
#[must_use]
pub fn reply_line(line: &[u8]) -> Vec<u8> {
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

fn status<E>(built: Result<Status<'_>, E>, fallback: &[u8]) -> Vec<u8> {
    match built {
        Ok(status) => encode(&Response::Status(status)),
        Err(_) => fallback.to_vec(),
    }
}

fn encode(response: &Response<'_>) -> Vec<u8> {
    ResponseCodec::new().encode(response).dump()
}
