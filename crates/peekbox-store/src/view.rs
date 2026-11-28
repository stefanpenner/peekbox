//! Visible mailbox view. Start at the newest confirmed snapshot.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::key::{parse_manifest_key, path_id, sha256_hex};
use crate::manifest::{is_complete, Entry, Kind, Manifest};
use crate::uid::synth_uid;

/// One listed manifest body. The key is the object key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawManifest {
    /// Object key.
    pub key: String,
    /// Stored bytes.
    pub body: Vec<u8>,
}

/// IMAP snapshot for one mailbox.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct VisibleView {
    /// Tip sequence. Zero means the mailbox has no confirmed manifest.
    pub seq: u64,
    /// Always 1.
    pub uidvalidity: u32,
    /// Next uid. This is above every wire uid.
    pub uidnext: u32,
    /// Entries in wire uid order.
    pub entries: Vec<Entry>,
    /// True when the confirmed set has a fork.
    pub fork: bool,
}

#[derive(Clone)]
struct Loaded {
    key: String,
    manifest: Manifest,
    confirmed: bool,
}

/// One chain read. `tip` is the stored manifest the writer merges onto.
/// Its uid is the merge uid, not the wire uid.
pub(crate) struct ChainRead {
    /// IMAP view.
    pub view: VisibleView,
    /// Confirmed tip. `None` means the mailbox has no confirmed manifest.
    pub tip: Option<Manifest>,
}

/// Build the view. Invalid and incomplete manifests are skipped.
///
/// Every complete manifest contributes its `jmap_id`s. A newer snapshot does not hide an older id.
/// The wire uid is [`synth_uid`] of that id. The oldest key that holds the id claims it.
/// A confirm stamp shares its parent with the next data manifest.
/// Fork counts confirmed manifests, so that pair is not a fork.
/// Two complete confirm manifests that share a parent are a fork.
/// A confirmed ancestor of the newest snapshot is not a fork.
/// On one chain, a later confirmed manifest supplies flags and the internal date.
/// Blob and size stay on the first key. A shared parent keeps the lowest key flags.
///
/// # Errors
///
/// Returns `UidCollision` when a wire uid cannot be assigned.
/// Returns invalid when `uidnext` would pass `u32::MAX`.
pub fn visible_view(
    account: &str,
    mailbox: &str,
    raws: &[RawManifest],
    blob_sizes: &BTreeMap<String, u64>,
) -> Result<VisibleView, Error> {
    Ok(read_chain(account, mailbox, raws, blob_sizes)?.view)
}

pub(crate) fn read_chain(
    account: &str,
    mailbox: &str,
    raws: &[RawManifest],
    blob_sizes: &BTreeMap<String, u64>,
) -> Result<ChainRead, Error> {
    let loaded = load(account, mailbox, raws, blob_sizes);
    let start = newest_snapshot(&loaded);
    let confirmed: Vec<Loaded> = loaded
        .iter()
        .filter(|item| item.confirmed)
        .cloned()
        .collect();
    let (tip, chain, walk_fork) = walk(start, &confirmed);
    let fork = walk_fork
        || shared_parent(&confirmed)
        || shared_confirm(&loaded)
        || off_chain(&confirmed, &chain)
        || snapshot_omits_older(&loaded);
    let entries = assign_uids(&loaded)?;
    let seq = tip.as_ref().map_or(0, |item| item.manifest.seq);
    let uidnext = view_uidnext(tip.as_ref(), &entries)?;
    Ok(ChainRead {
        view: VisibleView {
            seq,
            uidvalidity: 1,
            uidnext,
            entries,
            fork,
        },
        tip: tip.map(|item| item.manifest),
    })
}

fn load(
    account: &str,
    mailbox: &str,
    raws: &[RawManifest],
    blob_sizes: &BTreeMap<String, u64>,
) -> Vec<Loaded> {
    let mut parsed = Vec::new();
    for raw in raws {
        let Some(item) = accept(account, mailbox, raw, blob_sizes) else {
            continue;
        };
        parsed.push(item);
    }
    let confirmed_seq: BTreeSet<u64> = parsed
        .iter()
        .filter(|item| {
            parsed
                .iter()
                .any(|other| other.key != item.key && other.manifest.parent == item.manifest.seq)
        })
        .map(|item| item.manifest.seq)
        .collect();
    parsed
        .into_iter()
        .map(|mut item| {
            item.confirmed = confirmed_seq.contains(&item.manifest.seq);
            item
        })
        .collect()
}

/// A body the reader keeps. The key hash, the seq, and the account must match.
pub(crate) fn reader_keeps(
    account: &str,
    mailbox: &str,
    key: &str,
    body: &[u8],
    manifest: &Manifest,
    blob_sizes: &BTreeMap<String, u64>,
) -> bool {
    let Some(parsed) = parse_manifest_key(key) else {
        return false;
    };
    if parsed.account != path_id(account) || parsed.mailbox != path_id(mailbox) {
        return false;
    }
    if manifest.account != account || manifest.mailbox != mailbox || manifest.seq != parsed.seq {
        return false;
    }
    sha256_hex(body).starts_with(parsed.hash16) && is_complete(manifest, blob_sizes)
}

fn accepted_manifest(
    account: &str,
    mailbox: &str,
    key: &str,
    body: &[u8],
    blob_sizes: &BTreeMap<String, u64>,
) -> Option<Manifest> {
    let manifest = Manifest::parse(body).ok()?;
    reader_keeps(account, mailbox, key, body, &manifest, blob_sizes).then_some(manifest)
}

fn accept(
    account: &str,
    mailbox: &str,
    raw: &RawManifest,
    blob_sizes: &BTreeMap<String, u64>,
) -> Option<Loaded> {
    let manifest = accepted_manifest(account, mailbox, &raw.key, &raw.body, blob_sizes)?;
    Some(Loaded {
        key: raw.key.clone(),
        manifest,
        confirmed: false,
    })
}

fn newest_snapshot(loaded: &[Loaded]) -> Option<Loaded> {
    loaded
        .iter()
        .filter(|item| item.confirmed && item.manifest.kind == Kind::Snapshot)
        .min_by(|left, right| {
            right
                .manifest
                .seq
                .cmp(&left.manifest.seq)
                .then_with(|| left.key.cmp(&right.key))
        })
        .cloned()
}

fn walk(start: Option<Loaded>, confirmed: &[Loaded]) -> (Option<Loaded>, Vec<String>, bool) {
    let mut fork = false;
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current = if let Some(start) = start {
        seen.insert(start.key.clone());
        chain.push(start.key.clone());
        start
    } else {
        Loaded {
            key: String::new(),
            manifest: empty_cursor(),
            confirmed: false,
        }
    };
    loop {
        let (next, branched) = children_of(&current, confirmed);
        if branched {
            fork = true;
        }
        let Some(next) = next else {
            break;
        };
        if !seen.insert(next.key.clone()) {
            fork = true;
            break;
        }
        if next.manifest.parent != current.manifest.seq {
            fork = true;
        }
        chain.push(next.key.clone());
        current = next;
    }
    let tip = if current.key.is_empty() {
        None
    } else {
        Some(current)
    };
    (tip, chain, fork)
}

fn children_of(current: &Loaded, confirmed: &[Loaded]) -> (Option<Loaded>, bool) {
    let mut kids: Vec<Loaded> = confirmed
        .iter()
        .filter(|item| item.manifest.parent == current.manifest.seq && item.key != current.key)
        .cloned()
        .collect();
    kids.sort_by(|left, right| left.key.cmp(&right.key));
    let branched = kids.len() > 1;
    (kids.into_iter().next(), branched)
}

fn empty_cursor() -> Manifest {
    Manifest {
        v: 1,
        seq: 0,
        parent: 0,
        kind: Kind::Snapshot,
        account: String::new(),
        mailbox: String::new(),
        uidvalidity: 1,
        uidnext: 1,
        jmap_state: None,
        entries: Vec::new(),
    }
}

fn snapshot_omits_older(loaded: &[Loaded]) -> bool {
    loaded.iter().any(|snap| {
        snap.manifest.kind == Kind::Snapshot
            && loaded.iter().any(|older| {
                older.manifest.seq < snap.manifest.seq
                    && older.manifest.entries.iter().any(|entry| {
                        !snap
                            .manifest
                            .entries
                            .iter()
                            .any(|kept| kept.jmap_id == entry.jmap_id)
                    })
            })
    })
}

fn shared_parent(confirmed: &[Loaded]) -> bool {
    let mut seen = BTreeSet::new();
    for item in confirmed {
        if !seen.insert(item.manifest.parent) {
            return true;
        }
    }
    false
}

fn shared_confirm(loaded: &[Loaded]) -> bool {
    let mut seen = BTreeSet::new();
    for item in loaded {
        if item.manifest.kind != Kind::Confirm {
            continue;
        }
        if !seen.insert(item.manifest.parent) {
            return true;
        }
    }
    false
}

fn shared_fork_ids(loaded: &[Loaded]) -> BTreeSet<String> {
    let mut counts: BTreeMap<(u64, &str), usize> = BTreeMap::new();
    for item in loaded.iter().filter(|item| item.confirmed) {
        let mut ids = BTreeSet::new();
        for entry in &item.manifest.entries {
            ids.insert(entry.jmap_id.as_str());
        }
        for id in ids {
            *counts.entry((item.manifest.parent, id)).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .filter(|(_key, count)| *count >= 2)
        .map(|((_parent, id), _count)| id.to_string())
        .collect()
}

fn ancestor_keys(confirmed: &[Loaded]) -> BTreeSet<&str> {
    let Some(start) = newest_snapshot(confirmed) else {
        return BTreeSet::new();
    };
    let mut keys = BTreeSet::new();
    let mut pending = vec![start.manifest.parent];
    let mut seen = BTreeSet::new();
    while let Some(parent) = pending.pop() {
        if !seen.insert(parent) {
            continue;
        }
        for item in confirmed {
            if item.manifest.seq != parent {
                continue;
            }
            if keys.insert(item.key.as_str()) {
                pending.push(item.manifest.parent);
            }
        }
    }
    keys
}

fn off_chain(confirmed: &[Loaded], chain: &[String]) -> bool {
    let ancestors = ancestor_keys(confirmed);
    confirmed.iter().any(|item| {
        !ancestors.contains(item.key.as_str()) && !chain.iter().any(|key| key == &item.key)
    })
}

fn assign_uids(loaded: &[Loaded]) -> Result<Vec<Entry>, Error> {
    let shared = shared_fork_ids(loaded);
    let mut ordered = loaded.to_vec();
    ordered.sort_by(|left, right| left.key.cmp(&right.key));
    let mut fields: BTreeMap<String, Entry> = BTreeMap::new();
    let mut used = BTreeSet::new();
    for item in &ordered {
        for entry in &item.manifest.entries {
            match fields.get_mut(&entry.jmap_id) {
                None => {
                    let mut kept = entry.clone();
                    kept.uid = synth_uid(&kept.jmap_id, &used)?;
                    used.insert(kept.uid);
                    fields.insert(kept.jmap_id.clone(), kept);
                }
                Some(kept) if item.confirmed && !shared.contains(&entry.jmap_id) => {
                    kept.flags.clone_from(&entry.flags);
                    kept.internaldate.clone_from(&entry.internaldate);
                }
                Some(_) => {}
            }
        }
    }
    let mut entries: Vec<Entry> = fields.into_values().collect();
    entries.sort_by_key(|entry| entry.uid);
    Ok(entries)
}

fn view_uidnext(tip: Option<&Loaded>, entries: &[Entry]) -> Result<u32, Error> {
    let mut uidnext = tip.map_or(1, |item| item.manifest.uidnext.max(1));
    for entry in entries {
        match entry.uid.checked_add(1) {
            Some(next) if next > uidnext => uidnext = next,
            Some(_) => {}
            None => return Err(Error::invalid("uidnext overflow")),
        }
    }
    Ok(uidnext)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::{visible_view, RawManifest, VisibleView};
    use crate::key::{hash16, manifest_key};
    use crate::manifest::{Entry, JmapState, Kind, Manifest};
    use crate::uid::synth_uid;

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn state(email: &str) -> JmapState {
        JmapState::new(email, "m1", "c1", "a1").unwrap()
    }

    fn entry(uid: u32, id: &str) -> Entry {
        Entry {
            uid,
            blob: HELLO.to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            size: 5,
            jmap_id: id.to_string(),
        }
    }

    fn manifest(
        seq: u64,
        parent: u64,
        kind: Kind,
        email: Option<&str>,
        entries: Vec<Entry>,
        uidnext: u32,
    ) -> Manifest {
        Manifest {
            v: 1,
            seq,
            parent,
            kind,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext,
            jmap_state: email.map(state),
            entries,
        }
    }

    fn raw(manifest: &Manifest) -> RawManifest {
        let body = manifest.canonical().unwrap();
        let hash = hash16(&body);
        RawManifest {
            key: manifest_key("", "acct", "box", manifest.seq, &hash),
            body,
        }
    }

    fn sizes() -> BTreeMap<String, u64> {
        BTreeMap::from([(HELLO.to_string(), 5)])
    }

    fn view(raws: &[RawManifest]) -> VisibleView {
        visible_view("acct", "box", raws, &sizes()).unwrap()
    }

    fn wire(id: &str) -> u32 {
        synth_uid(id, &BTreeSet::new()).unwrap()
    }

    fn ids(view: &VisibleView) -> Vec<(String, u32)> {
        view.entries
            .iter()
            .map(|entry| (entry.jmap_id.clone(), entry.uid))
            .collect()
    }

    #[test]
    fn snapshot_and_delta_are_visible_and_not_a_fork() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let delta = manifest(
            3,
            1,
            Kind::Delta,
            None,
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let delta_stamp = manifest(
            4,
            3,
            Kind::Confirm,
            Some("s2"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let got = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        assert!(!got.fork);
        assert_eq!(got.seq, 3);
        assert_eq!(
            ids(&got),
            vec![("A".to_string(), wire("A")), ("B".to_string(), wire("B"))]
        );
        assert_eq!(got.uidvalidity, 1);
        assert_eq!(got.uidnext, wire("A").max(wire("B")) + 1);
    }

    #[test]
    fn an_older_complete_manifest_stays_visible() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let later = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "B")], 2);
        let later_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "B")], 2);
        let got = view(&[raw(&snap), raw(&later), raw(&later_stamp)]);
        assert!(got.fork);
        assert_eq!(
            ids(&got),
            vec![("A".to_string(), wire("A")), ("B".to_string(), wire("B"))]
        );
        assert_eq!(got.seq, 3);
    }

    #[test]
    fn a_newer_snapshot_keeps_an_older_id() {
        let old = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "Z")], 2);
        let old_stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "Z")], 2);
        let snap = manifest(5, 2, Kind::Snapshot, Some("s5"), vec![entry(1, "A")], 2);
        let stamp = manifest(6, 5, Kind::Confirm, Some("s5"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&old), raw(&old_stamp), raw(&snap), raw(&stamp)]);
        let mut names: Vec<_> = got
            .entries
            .iter()
            .map(|entry| entry.jmap_id.clone())
            .collect();
        names.sort();
        assert_eq!(names, vec!["A".to_string(), "Z".to_string()]);
        assert!(got.fork);
        let uid_z = got
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "Z")
            .unwrap()
            .uid;
        assert_eq!(uid_z, wire("Z"));
    }

    #[test]
    fn invalid_and_incomplete_manifests_are_skipped() {
        let mut snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        snap.entries[0].blob = "ab".repeat(32);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let mut bad = raw(&snap);
        bad.body = b"{".to_vec();
        let got = view(&[bad, raw(&stamp)]);
        assert_eq!(ids(&got), vec![("A".to_string(), wire("A"))]);
        assert!(!got.fork);
    }

    #[test]
    fn two_confirmed_siblings_fork_and_keep_both_ids() {
        let root = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let root_stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let left = manifest(
            3,
            1,
            Kind::Delta,
            None,
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let left_stamp = manifest(
            4,
            3,
            Kind::Confirm,
            Some("sL"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let right = manifest(
            5,
            1,
            Kind::Delta,
            None,
            vec![entry(1, "A"), entry(2, "C")],
            3,
        );
        let right_stamp = manifest(
            6,
            5,
            Kind::Confirm,
            Some("sR"),
            vec![entry(1, "A"), entry(2, "C")],
            3,
        );
        let got = view(&[
            raw(&root),
            raw(&root_stamp),
            raw(&left),
            raw(&left_stamp),
            raw(&right),
            raw(&right_stamp),
        ]);
        assert!(got.fork);
        let mut names: Vec<_> = got
            .entries
            .iter()
            .map(|entry| entry.jmap_id.as_str())
            .collect();
        names.sort_unstable();
        assert_eq!(names, vec!["A", "B", "C"]);
    }

    #[test]
    fn higher_keys_keep_wire_uids() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let base = view(&[raw(&snap), raw(&stamp)]);
        let delta = manifest(
            3,
            1,
            Kind::Delta,
            None,
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let delta_stamp = manifest(
            4,
            3,
            Kind::Confirm,
            Some("s2"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let next = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        let old = ids(&base);
        let new = ids(&next);
        assert_eq!(new[0], old[0]);
        assert_eq!(new[1].0, "B");
    }

    #[test]
    fn a_later_key_keeps_the_older_id_wire_uid() {
        let old_id = "c91ff961dafb8451";
        let new_id = "c3e6ad9eba522318";
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, old_id)], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, old_id)], 2);
        let before = view(&[raw(&snap), raw(&stamp)]);
        assert_eq!(before.uidvalidity, 1);
        assert_eq!(before.entries[0].uid, 4_033_028_291);
        assert_ne!(before.entries[0].uid, 1);
        let delta = manifest(
            3,
            1,
            Kind::Delta,
            None,
            vec![entry(1, old_id), entry(2, new_id)],
            3,
        );
        let delta_stamp = manifest(
            4,
            3,
            Kind::Confirm,
            Some("s2"),
            vec![entry(1, old_id), entry(2, new_id)],
            3,
        );
        let next = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        assert_eq!(next.uidvalidity, 1);
        assert!(!next.fork);
        let kept = next
            .entries
            .iter()
            .find(|entry| entry.jmap_id == old_id)
            .unwrap();
        let added = next
            .entries
            .iter()
            .find(|entry| entry.jmap_id == new_id)
            .unwrap();
        assert_eq!(kept.uid, 4_033_028_291);
        assert_ne!(added.uid, kept.uid);
        assert_eq!(kept.flags, vec!["\\Seen".to_string()]);
        assert_ne!(kept.uid, 1);
        assert_ne!(added.uid, 2);
    }

    #[test]
    fn a_lower_key_does_not_change_the_wire_uid() {
        let higher = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "A")], 2);
        let higher_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "A")], 2);
        let before = view(&[raw(&higher), raw(&higher_stamp)]);
        assert_eq!(before.entries[0].uid, wire("A"));
        let lower = manifest(1, 0, Kind::Snapshot, Some("s0"), vec![entry(9, "A")], 10);
        let lower_stamp = manifest(2, 1, Kind::Confirm, Some("s0"), vec![entry(9, "A")], 10);
        let both = view(&[
            raw(&higher),
            raw(&higher_stamp),
            raw(&lower),
            raw(&lower_stamp),
        ]);
        let uid_a = both
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "A")
            .unwrap()
            .uid;
        assert_eq!(uid_a, before.entries[0].uid);
        assert_ne!(uid_a, 9);
    }

    #[test]
    fn stored_uid_is_not_the_wire_uid() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&snap), raw(&stamp)]);
        assert_eq!(got.entries[0].uid, wire("A"));
        assert_ne!(got.entries[0].uid, 1);
    }

    #[test]
    fn a_parent_cycle_returns() {
        let high = manifest(5, 7, Kind::Snapshot, Some("s5"), vec![entry(1, "A")], 2);
        let mid = manifest(6, 5, Kind::Confirm, Some("s6"), vec![entry(1, "A")], 2);
        let low = manifest(7, 6, Kind::Confirm, Some("s7"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&high), raw(&mid), raw(&low)]);
        assert_eq!(ids(&got), vec![("A".to_string(), wire("A"))]);
    }

    #[test]
    fn a_later_confirmed_manifest_supplies_flags_and_the_date() {
        let mut older = entry(1, "A");
        older.flags = vec!["\\Seen".to_string()];
        older.internaldate = "2026-11-27T00:00:00Z".to_string();
        let mut newer = entry(1, "A");
        newer.flags = vec!["\\Flagged".to_string()];
        newer.internaldate = "2026-11-28T00:00:00Z".to_string();
        newer.blob = "ab".repeat(32);
        newer.size = 4;
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![older.clone()], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![older.clone()], 2);
        let delta = manifest(3, 1, Kind::Delta, None, vec![newer.clone()], 2);
        let delta_stamp = manifest(4, 3, Kind::Confirm, Some("s2"), vec![newer], 2);
        let mut blob_sizes = sizes();
        blob_sizes.insert("ab".repeat(32), 4);
        let got = visible_view(
            "acct",
            "box",
            &[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)],
            &blob_sizes,
        )
        .unwrap();
        assert!(!got.fork);
        let row = &got.entries[0];
        assert_eq!(row.flags, vec!["\\Flagged".to_string()]);
        assert_eq!(row.internaldate, "2026-11-28T00:00:00Z");
        assert_eq!(row.blob, older.blob);
        assert_eq!(row.size, older.size);
        assert_eq!(row.uid, wire("A"));
    }

    #[test]
    fn a_shared_parent_keeps_the_lowest_key_flags() {
        let mut root_entry = entry(1, "A");
        root_entry.flags = vec!["\\Seen".to_string()];
        let mut left_entry = entry(1, "A");
        left_entry.flags = vec!["\\Flagged".to_string()];
        let mut right_entry = entry(1, "A");
        right_entry.flags = vec!["\\Answered".to_string()];
        let root = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![root_entry], 2);
        let root_stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let left = manifest(3, 1, Kind::Delta, None, vec![left_entry], 2);
        let left_stamp = manifest(4, 3, Kind::Confirm, Some("sL"), vec![entry(1, "A")], 2);
        let right = manifest(5, 1, Kind::Delta, None, vec![right_entry], 2);
        let right_stamp = manifest(6, 5, Kind::Confirm, Some("sR"), vec![entry(1, "A")], 2);
        let got = view(&[
            raw(&root),
            raw(&root_stamp),
            raw(&left),
            raw(&left_stamp),
            raw(&right),
            raw(&right_stamp),
        ]);
        assert!(got.fork);
        assert_eq!(got.entries[0].flags, vec!["\\Seen".to_string()]);
        assert_eq!(got.entries[0].blob, HELLO);
    }

    #[test]
    fn a_confirmed_parent_snapshot_is_not_a_fork() {
        let parent = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let child = manifest(
            2,
            1,
            Kind::Snapshot,
            Some("s2"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let stamp = manifest(
            3,
            2,
            Kind::Confirm,
            Some("s2"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let got = view(&[raw(&parent), raw(&child), raw(&stamp)]);
        let mut names: Vec<_> = got
            .entries
            .iter()
            .map(|entry| entry.jmap_id.clone())
            .collect();
        names.sort();
        assert_eq!(names, vec!["A".to_string(), "B".to_string()]);
        assert!(!got.fork);
    }

    #[test]
    fn two_complete_confirms_that_share_a_parent_are_a_fork() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let extra = manifest(3, 1, Kind::Confirm, Some("s3"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&snap), raw(&stamp), raw(&extra)]);
        assert!(got.fork);
        assert_eq!(ids(&got), vec![("A".to_string(), wire("A"))]);
    }
}
