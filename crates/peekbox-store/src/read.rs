//! Load a mailbox view from a [`crate::store::ReadStore`].

use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::manifest::Manifest;
use crate::store::ReadStore;
use crate::view::{read_kept, reader_keeps, RawManifest, VisibleView};

struct Parsed<'a> {
    key: &'a str,
    body: &'a [u8],
    manifest: Manifest,
}

/// List, load, and build the view. One not-found GET lists again.
///
/// # Errors
///
/// Returns missing when a listed key is still missing after the second list.
/// Returns shrunk when a pin id is on no loaded manifest. That error does not change the pin.
/// A pin id that a loaded manifest has, and that the view omits, is not an error.
pub fn mailbox<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
) -> Result<VisibleView, Error> {
    let loaded = load_stable(store, account, mailbox)?;
    let parsed = parse_bodies(&loaded);
    let sizes = blob_sizes(store, &parsed)?;
    let (kept, rest) = split_kept(account, mailbox, parsed, &sizes);
    let view = read_kept(&kept)?.view;
    store.note_fork(account, mailbox, view.fork);
    if let Some(pin) = pin {
        let known = manifest_ids(&kept, &rest);
        if pin_lost(pin, &view, &known) {
            return Err(Error::shrunk());
        }
    }
    Ok(view)
}

fn manifest_ids<'a>(kept: &'a [(String, Manifest)], rest: &'a [Manifest]) -> BTreeSet<&'a str> {
    kept.iter()
        .flat_map(|(_, manifest)| manifest.entries.iter())
        .chain(rest.iter().flat_map(|manifest| manifest.entries.iter()))
        .map(|entry| entry.jmap_id.as_str())
        .collect()
}

fn pin_lost(pin: &BTreeSet<String>, view: &VisibleView, known: &BTreeSet<&str>) -> bool {
    pin.iter().any(|id| {
        !view.entries.iter().any(|entry| entry.jmap_id == *id) && !known.contains(id.as_str())
    })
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

fn parse_bodies(loaded: &[RawManifest]) -> Vec<Parsed<'_>> {
    let mut parsed = Vec::new();
    for raw in loaded {
        let Ok(manifest) = Manifest::parse(&raw.body) else {
            continue;
        };
        parsed.push(Parsed {
            key: &raw.key,
            body: &raw.body,
            manifest,
        });
    }
    parsed
}

fn blob_sizes<S: ReadStore + ?Sized>(
    store: &S,
    parsed: &[Parsed<'_>],
) -> Result<BTreeMap<String, u64>, Error> {
    let mut sizes = BTreeMap::new();
    for item in parsed {
        for entry in &item.manifest.entries {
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

fn split_kept(
    account: &str,
    mailbox: &str,
    parsed: Vec<Parsed<'_>>,
    sizes: &BTreeMap<String, u64>,
) -> (Vec<(String, Manifest)>, Vec<Manifest>) {
    let mut kept = Vec::new();
    let mut rest = Vec::new();
    for item in parsed {
        if reader_keeps(account, mailbox, item.key, item.body, &item.manifest, sizes) {
            kept.push((item.key.to_string(), item.manifest));
        } else {
            rest.push(item.manifest);
        }
    }
    (kept, rest)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::mailbox;
    use crate::key::{self, blob_key, manifest_key};
    use crate::manifest::{self, Entry, Kind, Manifest};
    use crate::memory::MemoryStore;
    use crate::store::ReadStore;
    use crate::test_state::state;
    use crate::view::{visible_view, RawManifest};

    const ACCOUNT: &str = "a/b";
    const TOKEN: &str = "x612f62";
    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    const GONE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn entry(id: &str, blob: &str, size: u64) -> Entry {
        Entry {
            uid: 1,
            blob: blob.to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            size,
            jmap_id: id.to_string(),
        }
    }

    fn manifest(seq: u64, parent: u64, kind: Kind, id: &str, blob: &str, size: u64) -> Manifest {
        Manifest {
            v: 1,
            seq,
            parent,
            kind,
            account: ACCOUNT.to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext: 2,
            jmap_state: Some(state("s1")),
            entries: vec![entry(id, blob, size)],
        }
    }

    fn plant(store: &MemoryStore, manifest: &Manifest, hash: Option<&str>) {
        let body = manifest.canonical().unwrap();
        let hash = match hash {
            Some(hash) => hash.to_string(),
            None => key::hash16(&body),
        };
        let key = manifest_key("", ACCOUNT, "box", manifest.seq, &hash);
        store.plant(&key, &body);
    }

    fn plant_at(store: &MemoryStore, key_seq: u64, manifest: &Manifest) {
        let body = manifest.canonical().unwrap();
        let hash = key::hash16(&body);
        let key = manifest_key("", ACCOUNT, "box", key_seq, &hash);
        store.plant(&key, &body);
    }

    fn planted() -> MemoryStore {
        let store = MemoryStore::new("");
        store.plant(&blob_key("", HELLO), b"hello");
        plant(&store, &manifest(1, 0, Kind::Snapshot, "A", HELLO, 5), None);
        plant(&store, &manifest(2, 1, Kind::Confirm, "A", HELLO, 5), None);
        plant(&store, &manifest(3, 1, Kind::Confirm, "A", HELLO, 5), None);
        store.plant(
            &manifest_key("", ACCOUNT, "box", 4, "0123456789abcdef"),
            b"{",
        );
        let mut evil = manifest(5, 0, Kind::Snapshot, "E", HELLO, 5);
        evil.account = "evil".to_string();
        plant(&store, &evil, None);
        plant_at(&store, 7, &manifest(6, 0, Kind::Snapshot, "S", HELLO, 5));
        plant(&store, &manifest(8, 0, Kind::Snapshot, "B", GONE, 4), None);
        let mismatch = manifest(9, 0, Kind::Snapshot, "H", HELLO, 5);
        let body = mismatch.canonical().unwrap();
        assert_ne!(key::hash16(&body), "fedcba9876543210");
        plant(&store, &mismatch, Some("fedcba9876543210"));
        store
    }

    fn listed(store: &MemoryStore, account: &str) -> Vec<RawManifest> {
        store
            .list_manifests(account, "box")
            .unwrap()
            .into_iter()
            .map(|key| {
                let body = store.load_manifest(&key).unwrap().unwrap();
                RawManifest { key, body }
            })
            .collect()
    }

    fn head_sizes(store: &MemoryStore, raws: &[RawManifest]) -> BTreeMap<String, u64> {
        let mut sizes = BTreeMap::new();
        for raw in raws {
            let Ok(manifest) = Manifest::parse(&raw.body) else {
                continue;
            };
            for row in &manifest.entries {
                if sizes.contains_key(&row.blob) {
                    continue;
                }
                if let Some(size) = store.head_blob(&row.blob).unwrap() {
                    sizes.insert(row.blob.clone(), size);
                }
            }
        }
        sizes
    }

    #[test]
    fn mailbox_parses_each_stored_body_once() {
        assert_eq!(key::path_id(ACCOUNT), key::path_id(TOKEN));
        let store = planted();
        let raws = listed(&store, ACCOUNT);
        let expected = visible_view(ACCOUNT, "box", &raws, &head_sizes(&store, &raws)).unwrap();
        assert!(expected.fork);
        assert_eq!(expected.entries.len(), 1);
        assert_eq!(expected.entries[0].jmap_id, "A");
        assert_eq!(expected.entries[0].uid, 1);
        let token_raws = listed(&store, TOKEN);
        let token_view =
            visible_view(TOKEN, "box", &token_raws, &head_sizes(&store, &token_raws)).unwrap();
        assert!(token_view.entries.is_empty());

        manifest::reset_parse_count();
        let view = mailbox(&store, ACCOUNT, "box", None).unwrap();
        assert_eq!(manifest::parse_count(), u64::try_from(raws.len()).unwrap());
        assert_eq!(view, expected);

        manifest::reset_parse_count();
        let shared = mailbox(&store, TOKEN, "box", None).unwrap();
        assert_eq!(
            manifest::parse_count(),
            u64::try_from(token_raws.len()).unwrap()
        );
        assert_eq!(shared, token_view);
    }
}
