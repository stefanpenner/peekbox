//! One shared reader. The server clones the handle per socket.
//! `Metered` records a Garage sample for each call. A list also reads the admin object.

use std::sync::Arc;
use std::time::Instant;

use peekbox_metrics::Metrics;
use peekbox_store::{MailboxList, ReadStore};
use serde::Deserialize;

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

/// A reader that records one Garage sample for each store call.
#[derive(Clone)]
pub(crate) struct Metered<S> {
    inner: S,
    metrics: Arc<Metrics>,
}

#[derive(Deserialize)]
struct AdminPrune {
    last_prune_unix: u64,
}

impl<S> Metered<S> {
    pub(crate) fn new(inner: S, metrics: Arc<Metrics>) -> Self {
        Self { inner, metrics }
    }
}

impl<S: ReadStore> Metered<S> {
    fn call<T>(
        &self,
        op: &str,
        work: impl FnOnce() -> Result<T, peekbox_store::Error>,
    ) -> Result<T, peekbox_store::Error> {
        let started = Instant::now();
        let result = work();
        self.metrics
            .observe_garage(op, started.elapsed().as_secs_f64());
        if result.is_err() {
            self.metrics.record_garage_error(op);
        }
        result
    }

    /// LIST has the object count. The admin object has the prune time.
    fn note_mailbox(&self, account: &str, mailbox: &str, keys: &[String]) {
        if let Ok(count) = i64::try_from(keys.len()) {
            self.metrics.set_manifest_count(account, mailbox, count);
        }
        let Some(prefix) = prefix_of(keys, account, mailbox) else {
            return;
        };
        let key = peekbox_store::key::admin_prune_key(&prefix, account, mailbox);
        let Ok(Some(bytes)) = self.call("GET", || self.inner.load_manifest(&key)) else {
            return;
        };
        let Ok(admin) = serde_json::from_slice::<AdminPrune>(&bytes) else {
            return;
        };
        let Ok(unix) = i64::try_from(admin.last_prune_unix) else {
            return;
        };
        self.metrics.set_manifest_last_prune(account, mailbox, unix);
    }
}

impl<S: ReadStore> ReadStore for Metered<S> {
    fn list_manifests(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<String>, peekbox_store::Error> {
        let keys = self.call("LIST", || self.inner.list_manifests(account, mailbox))?;
        self.note_mailbox(account, mailbox, &keys);
        Ok(keys)
    }

    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
        self.call("GET", || self.inner.load_manifest(key))
    }

    fn head_blob(&self, hash: &str) -> Result<Option<u64>, peekbox_store::Error> {
        self.call("HEAD", || self.inner.head_blob(hash))
    }

    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
        self.call("GET", || self.inner.get_blob(hash))
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, peekbox_store::Error> {
        self.call("GET", || self.inner.load_mailbox_list(account))
    }
}

fn prefix_of(keys: &[String], account: &str, mailbox: &str) -> Option<String> {
    let marker = format!(
        "manifests/{}/{}/",
        peekbox_store::key::path_id(account),
        peekbox_store::key::path_id(mailbox)
    );
    keys.iter().find_map(|key| {
        let at = key.find(&marker)?;
        Some(key[..at].trim_end_matches('/').to_owned())
    })
}
