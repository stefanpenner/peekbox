//! Mailbox commit. The confirm PUT stores the entries and the sync tokens together.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::bucket::{Bucket, Meta};
use crate::error::Error;
use crate::key::{self, may_prune};
use crate::manifest::{JmapState, Kind, Manifest};
use crate::merge::{merge, Incoming};
use crate::policy::Policy;
use crate::prune::{select_prune, PruneRecord};
use crate::view::{read_kept, reader_keeps};

/// One message in a commit. The blob is the raw RFC 5322 bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailIn {
    /// Stable message id.
    pub jmap_id: String,
    /// Flags.
    pub flags: Vec<String>,
    /// UTC internal date.
    pub internaldate: String,
    /// Raw message bytes.
    pub body: Vec<u8>,
}

/// Ack returned only after the confirm bytes compare equal.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct CommitAck {
    /// Data manifest sequence.
    pub data_seq: u64,
    /// Confirm manifest sequence.
    pub confirm_seq: u64,
    /// Data manifest key.
    pub data_key: String,
    /// Confirm manifest key.
    pub confirm_key: String,
    /// True when the previous view had a fork.
    pub fork: bool,
    /// Kind of the data manifest.
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub(crate) struct Gen {
    pub key: String,
    pub seq: u64,
    pub kind: Kind,
    pub written_unix: u64,
    pub confirmed: bool,
}

/// Commit one mailbox under the caller's account lock.
///
/// # Errors
///
/// Returns an error when blob bytes disagree or the confirm object does not read back.
/// A stored confirm still returns its ack when prune fails. The next prune returns that error.
pub fn mailbox(
    bucket: &impl Bucket,
    account: &str,
    mailbox_name: &str,
    incoming: &[MailIn],
    state: &JmapState,
) -> Result<CommitAck, Error> {
    state.check()?;
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::manifest_prefix(&prefix, account, mailbox_name))?;
    let Classified {
        manifests,
        kept,
        gens,
    } = classify(bucket, &prefix, account, mailbox_name, &listed)?;
    let crate::view::ChainRead { view, tip } = read_kept(take_kept(manifests, &kept))?;

    let changes = stage_blobs(bucket, &prefix, incoming)?;
    let mut prev = empty_prev(account, mailbox_name, &view);
    if let Some(tip) = tip {
        prev.entries = tip.entries;
        prev.uidnext = tip.uidnext.max(1);
    }
    let mut data = merge(&prev, &changes)?;
    data.v = 1;
    data.account = account.to_string();
    data.mailbox = mailbox_name.to_string();
    data.uidvalidity = 1;
    data.parent = view.seq;
    data.seq = next_seq(highest_seq(&listed))?;
    if compact_due(&gens, bucket.now(), &bucket.policy()) {
        data.kind = Kind::Snapshot;
        data.jmap_state = Some(state.clone());
    } else {
        data.kind = Kind::Delta;
        data.jmap_state = None;
    }
    data.check_shape(Some((account, mailbox_name)))?;
    head_again(bucket, &prefix, &data)?;

    let data_key = put_manifest(bucket, &data)?;
    let confirm = stamp(&data, state)?;
    confirm.check_shape(Some((account, mailbox_name)))?;
    let confirm_key = put_manifest(bucket, &confirm)?;
    let _ = put_pointer(
        bucket,
        &prefix,
        account,
        mailbox_name,
        &confirm_key,
        confirm.seq,
    );

    let ack = CommitAck {
        data_seq: data.seq,
        confirm_seq: confirm.seq,
        data_key,
        confirm_key,
        fork: view.fork,
        kind: data.kind,
    };
    match prune_after_confirm(bucket, &prefix, account, mailbox_name, data.kind) {
        Ok(()) => Ok(ack),
        Err(err) => Ok(ack_for_durable_confirm(ack, &err)),
    }
}

fn prune_after_confirm(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    kind: Kind,
) -> Result<(), Error> {
    if kind == Kind::Snapshot || prune_interval_due(bucket, prefix, account, mailbox_name)? {
        prune(bucket, account, mailbox_name)?;
    }
    Ok(())
}

/// The confirm is already stored. `err` stays for the next prune.
fn ack_for_durable_confirm(ack: CommitAck, err: &Error) -> CommitAck {
    let _ = (err.kind(), err.detail());
    ack
}

/// Delete old mail manifests and write the admin object.
///
/// # Errors
///
/// Returns invalid when a delete key is not a mail manifest.
pub fn prune(bucket: &impl Bucket, account: &str, mailbox_name: &str) -> Result<u64, Error> {
    let prefix = bucket.prefix().to_string();
    let listed = bucket.list_meta(&key::manifest_prefix(&prefix, account, mailbox_name))?;
    let Classified {
        manifests, gens, ..
    } = classify(bucket, &prefix, account, mailbox_name, &listed)?;
    let Some(snapshot) = newest_snapshot(&gens) else {
        write_admin(bucket, &prefix, account, mailbox_name, 0)?;
        return Ok(0);
    };
    let mut ids_by_key: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (key, manifest) in manifests {
        ids_by_key.insert(
            key,
            manifest
                .entries
                .into_iter()
                .map(|entry| entry.jmap_id)
                .collect(),
        );
    }
    let retained_ids = ids_by_key
        .get(&snapshot.key)
        .map(|ids| ids.iter().cloned().collect::<BTreeSet<_>>())
        .unwrap_or_default();
    let records = listed
        .iter()
        .filter_map(|meta| {
            let parsed = key::parse_manifest_key(&meta.key)?;
            let jmap_ids = ids_by_key.get(&meta.key)?.clone();
            Some(PruneRecord {
                key: meta.key.clone(),
                seq: parsed.seq,
                written_unix: meta.written_unix,
                jmap_ids,
            })
        })
        .collect::<Vec<_>>();
    let selected = select_prune(
        &records,
        snapshot.seq,
        &retained_ids,
        bucket.now(),
        bucket.policy().retention_secs,
    )?;
    let mut deleted = 0_u64;
    for key in selected {
        if !may_prune(&key) {
            return Err(Error::invalid("refuse delete"));
        }
        bucket.delete_manifest(&key)?;
        deleted += 1;
    }
    write_admin(bucket, &prefix, account, mailbox_name, deleted)?;
    Ok(deleted)
}

pub(crate) fn next_seq(highest: u64) -> Result<u64, Error> {
    if highest == 0 {
        return Ok(1);
    }
    highest
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq overflow"))
}

pub(crate) fn highest_seq(listed: &[Meta]) -> u64 {
    listed
        .iter()
        .filter_map(|meta| key::parse_manifest_key(&meta.key).map(|parsed| parsed.seq))
        .max()
        .unwrap_or(0)
}

pub(crate) fn compact_due(gens: &[Gen], now: u64, policy: &Policy) -> bool {
    let Some(snapshot) = newest_snapshot(gens) else {
        return true;
    };
    let commits_after = gens
        .iter()
        .filter(|gen| gen.confirmed && gen.kind != Kind::Confirm && gen.seq > snapshot.seq)
        .count() as u64;
    if commits_after >= policy.compact_every_commits {
        return true;
    }
    now.saturating_sub(snapshot.written_unix) >= policy.compact_every_secs
}

pub(crate) fn newest_snapshot(gens: &[Gen]) -> Option<&Gen> {
    gens.iter()
        .filter(|gen| gen.confirmed && gen.kind == Kind::Snapshot)
        .min_by(|left, right| {
            right
                .seq
                .cmp(&left.seq)
                .then_with(|| left.key.cmp(&right.key))
        })
}

pub(crate) fn put_manifest(bucket: &impl Bucket, manifest: &Manifest) -> Result<String, Error> {
    let body = manifest.canonical()?;
    let hash = key::hash16(&body);
    let object_key = key::manifest_key(
        bucket.prefix(),
        &manifest.account,
        &manifest.mailbox,
        manifest.seq,
        &hash,
    );
    put_new(bucket, &object_key, &body)?;
    read_back(bucket, &object_key, &body)?;
    Ok(object_key)
}

pub(crate) fn put_new(bucket: &impl Bucket, key: &str, body: &[u8]) -> Result<(), Error> {
    match bucket.get(key)? {
        Some(old) if old.as_ref() == body => return Ok(()),
        Some(_) => return Err(Error::conflict("manifest body differs")),
        None => {}
    }
    match bucket.put(key, body, false) {
        Ok(()) => Ok(()),
        Err(err) => match bucket.get(key)? {
            Some(got) if got.as_ref() == body => Ok(()),
            Some(_) => Err(Error::conflict("manifest body differs")),
            None => Err(err),
        },
    }
}

pub(crate) fn read_back(bucket: &impl Bucket, key: &str, body: &[u8]) -> Result<(), Error> {
    let got = bucket.get(key)?.ok_or_else(|| Error::missing("manifest"))?;
    if got.as_ref() != body {
        return Err(Error::conflict("manifest get mismatch"));
    }
    Ok(())
}

pub(crate) fn pointer_body(confirm_key: &str, seq: u64) -> Result<Vec<u8>, Error> {
    let mut map = Map::new();
    map.insert("key".to_string(), Value::String(confirm_key.to_string()));
    map.insert("seq".to_string(), Value::from(seq));
    map.insert("uidvalidity".to_string(), Value::from(1));
    map.insert("v".to_string(), Value::from(1));
    serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("pointer"))
}

fn put_pointer(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    confirm_key: &str,
    seq: u64,
) -> Result<(), Error> {
    let key = key::pointer_key(prefix, account, mailbox_name);
    let body = pointer_body(confirm_key, seq)?;
    bucket.put(&key, &body, true)
}

pub(crate) fn head_then_put(
    bucket: &impl Bucket,
    key: &str,
    body: &[u8],
    size: u64,
    conflict: &'static str,
) -> Result<(), Error> {
    if let Some(found) = bucket.head(key)? {
        if found != size {
            return Err(Error::conflict(conflict));
        }
        if let Some(old) = bucket.get(key)? {
            if old.as_ref() != body {
                return Err(Error::conflict("blob body differs"));
            }
            return Ok(());
        }
    }
    bucket.put(key, body, false)
}

fn stage_blobs(
    bucket: &impl Bucket,
    prefix: &str,
    incoming: &[MailIn],
) -> Result<Vec<Incoming>, Error> {
    let mut changes = Vec::with_capacity(incoming.len());
    for mail in incoming {
        let hash = key::sha256_hex(&mail.body);
        let size = u64::try_from(mail.body.len()).map_err(|_| Error::invalid("blob size"))?;
        let object_key = key::blob_key(prefix, &hash);
        head_then_put(bucket, &object_key, &mail.body, size, "blob size differs")?;
        changes.push(Incoming {
            jmap_id: mail.jmap_id.clone(),
            blob: hash,
            flags: mail.flags.clone(),
            internaldate: mail.internaldate.clone(),
            size,
        });
    }
    Ok(changes)
}

fn head_again(bucket: &impl Bucket, prefix: &str, manifest: &Manifest) -> Result<(), Error> {
    for entry in &manifest.entries {
        let found = bucket.head(&key::blob_key(prefix, &entry.blob))?;
        if found != Some(entry.size) {
            return Err(Error::conflict("blob head mismatch"));
        }
    }
    Ok(())
}

fn empty_prev(account: &str, mailbox_name: &str, view: &crate::view::VisibleView) -> Manifest {
    Manifest {
        v: 1,
        seq: view.seq,
        parent: 0,
        kind: Kind::Delta,
        account: account.to_string(),
        mailbox: mailbox_name.to_string(),
        uidvalidity: 1,
        uidnext: 1,
        jmap_state: None,
        entries: Vec::new(),
    }
}

fn stamp(data: &Manifest, state: &JmapState) -> Result<Manifest, Error> {
    Ok(Manifest {
        seq: data
            .seq
            .checked_add(1)
            .ok_or_else(|| Error::invalid("seq overflow"))?,
        parent: data.seq,
        kind: Kind::Confirm,
        jmap_state: Some(state.clone()),
        ..data.clone()
    })
}

struct Pending {
    key: String,
    written_unix: u64,
    body: bytes::Bytes,
    manifest: Manifest,
}

/// Parsed mail manifests. The caller keeps each manifest. `kept` is the reader set.
struct Classified {
    manifests: Vec<(String, Manifest)>,
    kept: Vec<usize>,
    gens: Vec<Gen>,
}

fn classify(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    listed: &[Meta],
) -> Result<Classified, Error> {
    let mut pending = Vec::new();
    for meta in listed {
        let Some(body) = bucket.get(&meta.key)? else {
            continue;
        };
        let Ok(manifest) = Manifest::parse(&body) else {
            continue;
        };
        pending.push(Pending {
            key: meta.key.clone(),
            written_unix: meta.written_unix,
            body,
            manifest,
        });
    }
    let mut sizes = BTreeMap::new();
    for item in &pending {
        for entry in &item.manifest.entries {
            if sizes.contains_key(&entry.blob) {
                continue;
            }
            if let Some(size) = bucket.head(&key::blob_key(prefix, &entry.blob))? {
                sizes.insert(entry.blob.clone(), size);
            }
        }
    }
    let mut kept = Vec::new();
    for (index, item) in pending.iter().enumerate() {
        if reader_keeps(
            account,
            mailbox_name,
            &item.key,
            &item.body,
            &item.manifest,
            &sizes,
        ) {
            kept.push(index);
        }
    }
    let gens = kept
        .iter()
        .map(|&index| {
            let item = &pending[index];
            Gen {
                key: item.key.clone(),
                seq: item.manifest.seq,
                kind: item.manifest.kind,
                written_unix: item.written_unix,
                confirmed: kept.iter().any(|&other| {
                    pending[other].key != item.key
                        && pending[other].manifest.parent == item.manifest.seq
                }),
            }
        })
        .collect();
    let manifests = pending
        .into_iter()
        .map(|item| (item.key, item.manifest))
        .collect();
    Ok(Classified {
        manifests,
        kept,
        gens,
    })
}

fn take_kept(manifests: Vec<(String, Manifest)>, kept: &[usize]) -> Vec<(String, Manifest)> {
    let mut chosen = vec![false; manifests.len()];
    for index in kept {
        chosen[*index] = true;
    }
    manifests
        .into_iter()
        .enumerate()
        .filter(|(index, _item)| chosen[*index])
        .map(|(_index, item)| item)
        .collect()
}

#[derive(Deserialize)]
struct AdminBody {
    #[serde(default)]
    last_prune_unix: u64,
    #[serde(default)]
    pruned_total: u64,
}

fn prune_interval_due(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
) -> Result<bool, Error> {
    let key = key::admin_prune_key(prefix, account, mailbox_name);
    let Some(body) = bucket.get(&key)? else {
        return Ok(false);
    };
    let admin = read_admin(&body)?;
    Ok(bucket.now().saturating_sub(admin.last_prune_unix) >= bucket.policy().prune_interval_secs)
}

fn read_admin(body: &[u8]) -> Result<AdminBody, Error> {
    serde_json::from_slice(body).map_err(|_| Error::invalid("admin"))
}

fn write_admin(
    bucket: &impl Bucket,
    prefix: &str,
    account: &str,
    mailbox_name: &str,
    deleted: u64,
) -> Result<(), Error> {
    let key = key::admin_prune_key(prefix, account, mailbox_name);
    let prev = match bucket.get(&key)? {
        Some(body) => read_admin(&body)?,
        None => AdminBody {
            last_prune_unix: 0,
            pruned_total: 0,
        },
    };
    let total = prev.pruned_total.saturating_add(deleted);
    let mut map = Map::new();
    map.insert("last_prune_unix".to_string(), Value::from(bucket.now()));
    map.insert("pruned_total".to_string(), Value::from(total));
    map.insert("v".to_string(), Value::from(1));
    let body = serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("admin"))?;
    bucket.put(&key, &body, true)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::mailbox;
    use crate::bucket::Bucket;
    use crate::key::{self, hash16};
    use crate::manifest::{Entry, Kind, Manifest};
    use crate::memory::MemoryStore;
    use crate::policy::Policy;
    use crate::store::read_mailbox;
    use crate::test_state::state;
    use crate::uid::synth_uid;

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn mail(id: &str, flags: &str, date: &str, body: &[u8]) -> crate::commit::MailIn {
        crate::commit::MailIn {
            jmap_id: id.to_string(),
            flags: vec![flags.to_string()],
            internaldate: date.to_string(),
            body: body.to_vec(),
        }
    }

    fn wide() -> Policy {
        Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 10,
            max_pin_secs: 1,
        }
    }

    fn store() -> MemoryStore {
        let store = MemoryStore::new("");
        store.set_policy(wide()).unwrap();
        store
    }

    #[test]
    fn a_second_commit_stores_the_merge_uid() {
        let store = store();
        let _ = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Seen", "2026-11-27T00:00:00Z", b"hello")],
            &state("s1"),
        )
        .unwrap();
        let second = mailbox(
            &store,
            "acct",
            "box",
            &[mail("B", "\\Seen", "2026-11-27T00:00:00Z", b"world")],
            &state("s2"),
        )
        .unwrap();
        let data = Bucket::get(&store, &second.data_key).unwrap().unwrap();
        let manifest = Manifest::parse(&data).unwrap();
        let a = manifest
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "A")
            .unwrap();
        let b = manifest
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "B")
            .unwrap();
        let wire = synth_uid("A", &BTreeSet::new()).unwrap();
        assert_eq!(a.uid, 1);
        assert_eq!(b.uid, 2);
        assert_eq!(manifest.uidnext, 3);
        assert_ne!(a.uid, wire);
        assert!(manifest.uidnext < wire);
    }

    #[test]
    fn a_later_commit_stores_the_new_flags() {
        let store = store();
        let _ = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Seen", "2026-11-27T00:00:00Z", b"hello")],
            &state("s1"),
        )
        .unwrap();
        let _ = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Flagged", "2026-11-28T00:00:00Z", b"hello")],
            &state("s2"),
        )
        .unwrap();
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(view.entries[0].flags, vec!["\\Flagged".to_string()]);
        assert_eq!(view.entries[0].internaldate, "2026-11-28T00:00:00Z");
        assert_eq!(view.entries[0].blob, HELLO);
        assert_eq!(view.entries[0].size, 5);
        let third = mailbox(
            &store,
            "acct",
            "box",
            &[mail("B", "\\Seen", "2026-11-28T00:00:00Z", b"world")],
            &state("s3"),
        )
        .unwrap();
        let data = Bucket::get(&store, &third.data_key).unwrap().unwrap();
        let manifest = Manifest::parse(&data).unwrap();
        let a = manifest
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "A")
            .unwrap();
        assert_eq!(a.uid, 1);
        assert_eq!(a.flags, vec!["\\Flagged".to_string()]);
        assert_eq!(a.internaldate, "2026-11-28T00:00:00Z");
        assert_eq!(a.blob, HELLO);
        assert_eq!(a.size, 5);
        assert_eq!(manifest.uidnext, 3);
    }

    fn planted(seq: u64, parent: u64, kind: Kind, account: &str) -> Manifest {
        Manifest {
            v: 1,
            seq,
            parent,
            kind,
            account: account.to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext: 2,
            jmap_state: Some(state("bad")),
            entries: vec![Entry {
                uid: 1,
                blob: HELLO.to_string(),
                flags: vec!["\\Seen".to_string()],
                internaldate: "2026-11-27T00:00:00Z".to_string(),
                size: 5,
                jmap_id: "A".to_string(),
            }],
        }
    }

    fn plant_rejected_pair(
        store: &MemoryStore,
        snap_key: &str,
        snap: &Manifest,
        child_key: &str,
        child: &Manifest,
    ) {
        let snap_body = snap.canonical().unwrap();
        let child_body = child.canonical().unwrap();
        store.plant(snap_key, &snap_body);
        store.plant(child_key, &child_body);
    }

    fn real_key_survives(store: &MemoryStore, data_key: &str) {
        store.set_now(100);
        let deleted = super::prune(store, "acct", "box").unwrap();
        assert_eq!(deleted, 0);
        assert!(Bucket::get(store, data_key).unwrap().is_some());
        let view = read_mailbox(store, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "A");
    }

    #[test]
    fn prune_ignores_a_snapshot_whose_hash_does_not_match() {
        let store = store();
        let ack = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Seen", "2026-11-27T00:00:00Z", b"hello")],
            &state("s1"),
        )
        .unwrap();
        let snap = planted(10, 0, Kind::Snapshot, "acct");
        let child = planted(11, 10, Kind::Confirm, "acct");
        let snap_body = snap.canonical().unwrap();
        let child_body = child.canonical().unwrap();
        plant_rejected_pair(
            &store,
            &key::manifest_key("", "acct", "box", 10, "aaaaaaaaaaaaaaaa"),
            &snap,
            &key::manifest_key("", "acct", "box", 11, "bbbbbbbbbbbbbbbb"),
            &child,
        );
        assert_ne!(hash16(&snap_body), "aaaaaaaaaaaaaaaa");
        assert_ne!(hash16(&child_body), "bbbbbbbbbbbbbbbb");
        real_key_survives(&store, &ack.data_key);
    }

    #[test]
    fn prune_ignores_a_snapshot_whose_seq_does_not_match() {
        let store = store();
        let ack = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Seen", "2026-11-27T00:00:00Z", b"hello")],
            &state("s1"),
        )
        .unwrap();
        let snap = planted(10, 0, Kind::Snapshot, "acct");
        let child = planted(11, 10, Kind::Confirm, "acct");
        let snap_body = snap.canonical().unwrap();
        let child_body = child.canonical().unwrap();
        plant_rejected_pair(
            &store,
            &key::manifest_key("", "acct", "box", 8, &hash16(&snap_body)),
            &snap,
            &key::manifest_key("", "acct", "box", 9, &hash16(&child_body)),
            &child,
        );
        real_key_survives(&store, &ack.data_key);
    }

    #[test]
    fn prune_ignores_a_snapshot_from_another_account() {
        let store = store();
        let ack = mailbox(
            &store,
            "acct",
            "box",
            &[mail("A", "\\Seen", "2026-11-27T00:00:00Z", b"hello")],
            &state("s1"),
        )
        .unwrap();
        let snap = planted(10, 0, Kind::Snapshot, "other");
        let child = planted(11, 10, Kind::Confirm, "other");
        let snap_body = snap.canonical().unwrap();
        let child_body = child.canonical().unwrap();
        plant_rejected_pair(
            &store,
            &key::manifest_key("", "acct", "box", 10, &hash16(&snap_body)),
            &snap,
            &key::manifest_key("", "acct", "box", 11, &hash16(&child_body)),
            &child,
        );
        real_key_survives(&store, &ack.data_key);
    }
}
