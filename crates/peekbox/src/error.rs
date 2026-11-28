//! One static error. The text has no password, token, or path.

use std::fmt;

/// Why the server could not start or load.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The TOML is not a peekbox config.
    Config,
    /// The certificate or key cannot be used.
    Tls,
    /// A listener did not bind.
    Bind,
    /// The store did not open.
    Store,
    /// The process did not receive a stop signal.
    Signal,
}

/// A startup failure. The text is static.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct Error {
    kind: ErrorKind,
    detail: &'static str,
}

impl Error {
    /// The config text is not usable.
    pub const fn config() -> Self {
        Self {
            kind: ErrorKind::Config,
            detail: "config",
        }
    }

    /// The certificate or the key is not usable.
    pub const fn tls() -> Self {
        Self {
            kind: ErrorKind::Tls,
            detail: "tls",
        }
    }

    /// The listener did not bind.
    pub const fn bind() -> Self {
        Self {
            kind: ErrorKind::Bind,
            detail: "bind",
        }
    }

    /// The store did not open.
    pub const fn store() -> Self {
        Self {
            kind: ErrorKind::Store,
            detail: "store",
        }
    }

    /// The stop signal failed.
    pub const fn signal() -> Self {
        Self {
            kind: ErrorKind::Signal,
            detail: "signal",
        }
    }

    /// Failure class.
    #[must_use]
    pub const fn kind(self) -> ErrorKind {
        self.kind
    }

    /// Static text. This string has no secret.
    #[must_use]
    pub const fn detail(self) -> &'static str {
        self.detail
    }
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.detail)
    }
}

impl std::error::Error for Error {}
