//! One shared reader. The server clones the handle per socket.

use std::sync::Arc;

use peekbox_store::{MailboxList, ReadStore};

/// `Arc` around a [`ReadStore`]. Each session clones the handle.
#[must_use]
pub struct SharedStore<S> {
    inner: Arc<S>,
}

impl<S> Clone for SharedStore<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S> SharedStore<S> {
    /// Share `store` with every socket.
    pub fn new(store: S) -> Self {
        Self {
            inner: Arc::new(store),
        }
    }
}

impl<S: ReadStore> ReadStore for SharedStore<S> {
    fn list_manifests(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<String>, peekbox_store::Error> {
        self.inner.list_manifests(account, mailbox)
    }

    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
        self.inner.load_manifest(key)
    }

    fn head_blob(&self, hash: &str) -> Result<Option<u64>, peekbox_store::Error> {
        self.inner.head_blob(hash)
    }

    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
        self.inner.get_blob(hash)
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, peekbox_store::Error> {
        self.inner.load_mailbox_list(account)
    }
}
