//! Read-only IMAP commands.
//! A session parses a client line and answers from one store snapshot.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod body;
mod fetch;
mod mail;
mod names;
mod search;
mod session;
mod wire;

pub mod reject;
pub mod section;
pub mod seqset;

pub use session::{
    caps, id_reply, literal_header_end, literal_reject, literal_skip, missed_literal, needs_auth,
    serve_plain, LiteralReject, Session,
};
pub use wire::reply_line;
