//! Store failures. One kind plus a short detail.

use std::fmt;

/// Why a store call failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// The bytes or the arguments are not valid.
    Invalid,
    /// Four synth uid attempts were already used.
    UidCollision,
    /// A required object is missing.
    Missing,
    /// The stored object disagrees with the write.
    Conflict,
    /// The lock is already held.
    LockBusy,
    /// The read would emit a smaller `jmap_id` set than the pin.
    Shrunk,
    /// The backend call failed.
    Io,
}

/// One store error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    detail: String,
}

impl Error {
    /// Build an error.
    #[must_use]
    pub fn new(kind: ErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }

    /// Invalid input.
    #[must_use]
    pub fn invalid(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Invalid, detail)
    }

    /// Uid collision after the spec retries.
    #[must_use]
    pub fn uid_collision() -> Self {
        Self::new(ErrorKind::UidCollision, "synth uid collision")
    }

    /// Missing object.
    #[must_use]
    pub fn missing(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Missing, detail)
    }

    /// Conflicting object body or size.
    #[must_use]
    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, detail)
    }

    /// Account lock is held.
    #[must_use]
    pub fn lock_busy(account: &str) -> Self {
        Self::new(ErrorKind::LockBusy, account.to_string())
    }

    /// The pin set is not a subset of the new view.
    #[must_use]
    pub fn shrunk() -> Self {
        Self::new(ErrorKind::Shrunk, "jmap_id set is smaller than the pin")
    }

    /// Backend failure.
    #[must_use]
    pub fn io(detail: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io, detail)
    }

    /// The kind.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The detail text.
    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for Error {}
