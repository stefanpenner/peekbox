//! Load a mailbox view from a [`crate::store::ReadStore`].

use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::manifest::Manifest;
use crate::store::ReadStore;
use crate::view::{visible_view, RawManifest, VisibleView};

/// List, load, and build the view. One not-found GET lists again.
///
/// # Errors
///
/// Returns missing when a listed key is still missing after the second list.
/// Returns shrunk when the pin is not covered. That error does not change the pin.
pub fn mailbox<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
) -> Result<VisibleView, Error> {
    let loaded = load_stable(store, account, mailbox)?;
    let sizes = blob_sizes(store, &loaded)?;
    let view = visible_view(account, mailbox, &loaded, &sizes)?;
    store.note_fork(account, mailbox, view.fork);
    if let Some(pin) = pin {
        let covered = pin
            .iter()
            .all(|id| view.entries.iter().any(|entry| entry.jmap_id == *id));
        if !covered {
            return Err(Error::shrunk());
        }
    }
    Ok(view)
}

fn load_stable<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
) -> Result<Vec<RawManifest>, Error> {
    if let Some(loaded) = load_once(store, account, mailbox)? {
        return Ok(loaded);
    }
    load_once(store, account, mailbox)?.ok_or_else(|| Error::missing("manifest"))
}

fn load_once<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
) -> Result<Option<Vec<RawManifest>>, Error> {
    let keys = store.list_manifests(account, mailbox)?;
    let mut loaded = Vec::with_capacity(keys.len());
    for key in keys {
        match store.load_manifest(&key)? {
            Some(body) => loaded.push(RawManifest { key, body }),
            None => return Ok(None),
        }
    }
    Ok(Some(loaded))
}

fn blob_sizes<S: ReadStore + ?Sized>(
    store: &S,
    loaded: &[RawManifest],
) -> Result<BTreeMap<String, u64>, Error> {
    let mut sizes = BTreeMap::new();
    for raw in loaded {
        let Ok(manifest) = Manifest::parse(&raw.body) else {
            continue;
        };
        for entry in &manifest.entries {
            if sizes.contains_key(&entry.blob) {
                continue;
            }
            if let Some(size) = store.head_blob(&entry.blob)? {
                sizes.insert(entry.blob.clone(), size);
            }
        }
    }
    Ok(sizes)
}
