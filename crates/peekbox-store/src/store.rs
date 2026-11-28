//! Reader and writer traits. `ReadStore` has no put and no delete.

use std::collections::BTreeSet;

use crate::catalog::{ContactIn, MailboxList, MailboxRow};
use crate::commit::{CommitAck, MailIn};
use crate::error::Error;
use crate::manifest::JmapState;
use crate::view::VisibleView;

/// One manifest key from a list.
///
/// `written_unix` is absent when the backend has no object time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedManifest {
    /// Object key.
    pub key: String,
    /// Unix seconds of the write. Absent when the list has no object time.
    pub written_unix: Option<u64>,
}

/// Server read API. The server crate uses this trait only.
pub trait ReadStore {
    /// Manifest keys for one mailbox, in list order.
    ///
    /// # Errors
    ///
    /// Returns an io error when the list fails.
    fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error>;

    /// Manifest keys and the object time each list entry already has.
    ///
    /// The default has no object time. A backend that stored `written_unix` returns `Some`.
    ///
    /// # Errors
    ///
    /// Returns an io error when the list fails.
    fn list_manifest_meta(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<ListedManifest>, Error> {
        let keys = self.list_manifests(account, mailbox)?;
        Ok(keys
            .into_iter()
            .map(|key| ListedManifest {
                key,
                written_unix: None,
            })
            .collect())
    }

    /// One mailbox read observed `fork`. The default records nothing.
    fn note_fork(&self, _account: &str, _mailbox: &str, _fork: bool) {}

    /// Manifest bytes. `Ok(None)` means not found.
    ///
    /// # Errors
    ///
    /// Returns an io error when the read fails.
    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error>;

    /// Blob size for a SHA-256 hex. `Ok(None)` means not found.
    ///
    /// # Errors
    ///
    /// Returns an io error when the head fails.
    fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error>;

    /// Blob bytes. `Ok(None)` means not found.
    ///
    /// # Errors
    ///
    /// Returns an io error when the read fails.
    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error>;

    /// Visible mailbox list.
    ///
    /// # Errors
    ///
    /// Returns an io error when the list cannot be loaded.
    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error>;
}

/// Writer API. This trait is separate from [`ReadStore`].
pub trait CommitStore {
    /// Store blob bytes. Returns the lowercase SHA-256 hex.
    ///
    /// # Errors
    ///
    /// Returns conflict when the same hash is already stored with a different size.
    fn put_blob(&self, bytes: &[u8]) -> Result<String, Error>;

    /// Commit one mailbox batch.
    ///
    /// # Errors
    ///
    /// Returns an error when the lock is busy, a blob size disagrees, or the confirm readback fails.
    /// A lost pointer response does not fail the commit.
    fn commit_mailbox(
        &self,
        account: &str,
        mailbox: &str,
        incoming: &[MailIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error>;

    /// Commit the mailbox list.
    ///
    /// # Errors
    ///
    /// Returns an error when a row is invalid or the confirm readback fails.
    fn commit_mailbox_list(
        &self,
        account: &str,
        rows: &[MailboxRow],
        state: &JmapState,
    ) -> Result<CommitAck, Error>;

    /// Commit contacts.
    ///
    /// # Errors
    ///
    /// Returns an error when a contact blob cannot be stored or the confirm readback fails.
    fn commit_contacts(
        &self,
        account: &str,
        rows: &[ContactIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error>;

    /// Delete manifest keys selected by `select_prune`.
    ///
    /// # Errors
    ///
    /// Returns invalid when a selected key is not a mail manifest.
    fn prune_manifests(&self, account: &str, mailbox: &str) -> Result<u64, Error>;
}

/// Read one mailbox. A missing manifest GET lists again once.
///
/// # Errors
///
/// Returns missing when the second list still cannot load a key.
/// Returns shrunk when `pin` is set and an id disappeared. The caller keeps the pin.
pub fn read_mailbox<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
) -> Result<VisibleView, Error> {
    crate::read::mailbox(store, account, mailbox, pin)
}
