//! Sync object operations used by the commit path.

use bytes::Bytes;

use crate::error::Error;
use crate::policy::Policy;

/// One listed object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    /// Object key.
    pub key: String,
    /// Write time in unix seconds.
    pub written_unix: u64,
}

/// Backend primitives. `put` resolves a lost response before it returns.
pub trait Bucket {
    /// Key prefix. Empty means the bucket root.
    fn prefix(&self) -> &str;

    /// Objects under `prefix`.
    ///
    /// # Errors
    ///
    /// Returns an io error when the list fails.
    fn list_meta(&self, prefix: &str) -> Result<Vec<Meta>, Error>;

    /// Object bytes. `Ok(None)` means not found.
    ///
    /// # Errors
    ///
    /// Returns an io error when the read fails.
    fn get(&self, key: &str) -> Result<Option<Bytes>, Error>;

    /// Object size. `Ok(None)` means not found.
    ///
    /// # Errors
    ///
    /// Returns an io error when the head fails.
    fn head(&self, key: &str) -> Result<Option<u64>, Error>;

    /// Store one object. `replace` allows a new body on an existing key.
    ///
    /// # Errors
    ///
    /// Returns conflict when the key exists with a different body and `replace` is false.
    /// Returns io when the put fails and the body is not stored.
    fn put(&self, key: &str, body: &[u8], replace: bool) -> Result<(), Error>;

    /// Delete one mail manifest key.
    ///
    /// # Errors
    ///
    /// Returns invalid when the key is not a mail manifest.
    fn delete_manifest(&self, key: &str) -> Result<(), Error>;

    /// Clock in unix seconds.
    fn now(&self) -> u64;

    /// Compact and prune limits.
    fn policy(&self) -> Policy;
}
