//! Read-only IMAP commands.
//! A session parses a client line and answers from one store snapshot.

#![forbid(unsafe_code)]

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

pub use session::{literal_header_end, serve_plain, Session};
