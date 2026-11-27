//! One denial for a bad user and a bad password.

use std::fmt;

/// Why a check failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The credentials are not valid.
    Denied,
    /// The local config or the secret file is not usable.
    Unavailable,
}

/// A credential failure. The text is static, so it cannot hold a password or a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct Error {
    kind: ErrorKind,
    detail: &'static str,
}

impl Error {
    /// The same error for a bad user, a bad password, and a bad token.
    pub const fn denied() -> Self {
        Self {
            kind: ErrorKind::Denied,
            detail: "authentication failed",
        }
    }

    /// The auth config is not usable.
    pub const fn config() -> Self {
        Self {
            kind: ErrorKind::Unavailable,
            detail: "auth config",
        }
    }

    /// The client secret file is missing, empty, or not usable.
    pub const fn secret_file() -> Self {
        Self {
            kind: ErrorKind::Unavailable,
            detail: "client secret file",
        }
    }

    /// Failure class.
    #[must_use]
    pub const fn kind(self) -> ErrorKind {
        self.kind
    }

    /// Static text. This string does not contain a password or a token.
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

#[cfg(test)]
mod tests {
    use super::{Error, ErrorKind};

    #[test]
    fn denied_text_is_static() {
        let error = Error::denied();
        assert_eq!(error.kind(), ErrorKind::Denied);
        assert_eq!(error.detail(), "authentication failed");
        assert_eq!(error.to_string(), "authentication failed");
        assert_eq!(format!("{error:?}"), format!("{:?}", Error::denied()));
    }
}
