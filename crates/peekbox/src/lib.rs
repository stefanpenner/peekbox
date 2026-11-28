//! Read-only IMAP server.
//! A socket checks auth, then one session serves a store snapshot.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod config;
mod error;
mod gate;
mod http;
mod serve;
mod store;
mod tls;
mod wire;

pub use config::{Config, Settings};
pub use error::{Error, ErrorKind};
pub use peekbox_auth::Directory;
pub use serve::{serve, Bound};
pub use store::SharedStore;
pub use tls::{install_crypto, load_files, server_config};
