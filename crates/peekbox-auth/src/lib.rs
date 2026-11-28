//! IMAP credential checks.
//! Load a [`Directory`], then check a password or a bearer token.
//! The crate does not speak IMAP. The only network call is Authelia introspection.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod bearer;
mod config;
mod error;
mod introspect;
mod login;
mod password;
mod plain;
mod secret;

pub use config::{url_ok, Directory, User};
pub use error::{Error, ErrorKind};
pub use login::{login_username, LOGIN_PASSWORD_CHALLENGE, LOGIN_USER_CHALLENGE};

#[cfg(test)]
mod test_support;
