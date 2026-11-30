//! Visible mailbox view. The chain tip supplies the ids.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::Error;
use crate::key::{parse_manifest_key, path_id, sha256_hex};
use crate::manifest::{is_complete, Entry, Kind, Manifest};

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
    /// Uid validity from the visible manifest. An empty mailbox uses 1.
    pub uidvalidity: u32,
    /// Next uid from the visible manifest. This is above every uid.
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
/// The wire uid is the stored uid.
pub(crate) struct ChainRead {
    /// IMAP view.
    pub view: VisibleView,
    /// Confirmed tip. `None` means the mailbox has no confirmed manifest.
    pub tip: Option<Manifest>,
}

/// Build the view. Invalid and incomplete manifests are skipped.
///
/// The ids are the entries on the chain tip. The tip may be a delta, a snapshot, or a confirm.
/// An id the tip omits is absent. An ancestor snapshot does not put that id back.
/// That omission is a removal, not a fork.
/// A fork keeps an id that a confirmed sibling holds.
/// The wire uid is the stored uid. The oldest key that holds the id claims it.
/// A confirm stamp shares its parent with the next data manifest.
/// Fork counts confirmed manifests, so that pair is not a fork.
/// Two complete confirm manifests that share a parent are a fork.
/// A confirmed ancestor of the newest snapshot is not a fork.
/// On one chain, a later confirmed manifest supplies flags and the internal date.
/// Blob and size stay on the first key. A shared parent keeps the lowest key flags.
/// `UIDNEXT` and `UIDVALIDITY` come from the visible manifest.
///
/// # Errors
///
/// Returns invalid when `uidnext` is not greater than every uid.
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
    finish(&load(account, mailbox, raws, blob_sizes))
}

/// Build the chain from manifests the caller already parsed and kept.
///
/// The caller ran [`reader_keeps`]. This function does not parse the body.
///
/// # Errors
///
/// Returns invalid when `uidnext` is not greater than every uid.
pub(crate) fn read_kept(items: Vec<(String, Manifest)>) -> Result<ChainRead, Error> {
    let loaded = items
        .into_iter()
        .map(|(key, manifest)| Loaded {
            key,
            manifest,
            confirmed: false,
        })
        .collect();
    finish(&mark_confirmed(loaded))
}

fn finish(loaded: &[Loaded]) -> Result<ChainRead, Error> {
    let links = confirmed_links(loaded);
    let scanned = walk(snapshot_link(loaded), &links);
    let chain: Vec<String> = scanned
        .chain
        .iter()
        .map(|id| loaded[*id].key.clone())
        .collect();
    let fork = scanned.fork
        || shared_parent(loaded)
        || shared_confirm(loaded)
        || off_chain(loaded, &chain);
    let entries = assign_uids(loaded);
    let tip_id = scanned
        .chain
        .last()
        .copied()
        .filter(|id| !loaded[*id].key.is_empty());
    let seq = tip_id.map_or(0, |id| loaded[id].manifest.seq);
    let source = visible_manifest(loaded);
    let uidnext = view_uidnext(source, &entries)?;
    let uidvalidity = source.map_or(1, |item| item.manifest.uidvalidity);
    let tip = tip_id.map(|id| loaded[id].manifest.clone());
    Ok(ChainRead {
        view: VisibleView {
            seq,
            uidvalidity,
            uidnext,
            entries,
            fork,
        },
        tip,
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
    mark_confirmed(parsed)
}

fn mark_confirmed(mut parsed: Vec<Loaded>) -> Vec<Loaded> {
    let confirmed_seq: BTreeSet<u64> = parsed
        .iter()
        .filter(|item| {
            parsed
                .iter()
                .any(|other| other.key != item.key && other.manifest.parent == item.manifest.seq)
        })
        .map(|item| item.manifest.seq)
        .collect();
    for item in &mut parsed {
        item.confirmed = confirmed_seq.contains(&item.manifest.seq);
    }
    parsed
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

/// One object the snapshot walk can follow.
#[derive(Clone, Copy)]
pub(crate) struct Link<'a> {
    /// Index in the caller's node list.
    pub id: usize,
    /// Object key.
    pub key: &'a str,
    /// Sequence.
    pub seq: u64,
    /// Parent sequence.
    pub parent: u64,
}

/// The chain, the sibling ids that lost the key sort, and the branch flag.
pub(crate) struct ChainWalk {
    /// Tip sequence. Zero when the chain is empty.
    pub tip_seq: u64,
    /// Chosen ids. The newest snapshot is first.
    pub chain: Vec<usize>,
    /// Confirmed siblings the walk did not follow.
    pub losing: Vec<usize>,
    /// True when two confirmed children share a parent.
    pub fork: bool,
}

/// Walk confirmed children from `start`. No start uses parent 0.
pub(crate) fn walk(start: Option<Link<'_>>, confirmed: &[Link<'_>]) -> ChainWalk {
    let mut fork = false;
    let mut chain = Vec::new();
    let mut losing = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current_key = "";
    let mut current_seq = 0;
    if let Some(start) = start {
        seen.insert(start.key);
        chain.push(start.id);
        current_key = start.key;
        current_seq = start.seq;
    }
    loop {
        let mut kids: Vec<&Link<'_>> = confirmed
            .iter()
            .filter(|item| item.parent == current_seq && item.key != current_key)
            .collect();
        kids.sort_by(|left, right| left.key.cmp(right.key));
        if kids.len() > 1 {
            fork = true;
            losing.extend(kids.iter().skip(1).map(|kid| kid.id));
        }
        let Some(next) = kids.first().copied() else {
            break;
        };
        if !seen.insert(next.key) {
            fork = true;
            break;
        }
        if next.parent != current_seq {
            fork = true;
        }
        chain.push(next.id);
        current_key = next.key;
        current_seq = next.seq;
    }
    ChainWalk {
        tip_seq: if chain.is_empty() { 0 } else { current_seq },
        chain,
        losing,
        fork,
    }
}

fn newest_snapshot(loaded: &[Loaded]) -> Option<usize> {
    loaded
        .iter()
        .enumerate()
        .filter(|(_, item)| item.confirmed && item.manifest.kind == Kind::Snapshot)
        .min_by(|(_, left), (_, right)| {
            right
                .manifest
                .seq
                .cmp(&left.manifest.seq)
                .then_with(|| left.key.cmp(&right.key))
        })
        .map(|(index, _)| index)
}

fn confirmed_links(loaded: &[Loaded]) -> Vec<Link<'_>> {
    loaded
        .iter()
        .enumerate()
        .filter(|(_, item)| item.confirmed)
        .map(|(id, item)| Link {
            id,
            key: item.key.as_str(),
            seq: item.manifest.seq,
            parent: item.manifest.parent,
        })
        .collect()
}

fn snapshot_link(loaded: &[Loaded]) -> Option<Link<'_>> {
    newest_snapshot(loaded).map(|id| Link {
        id,
        key: loaded[id].key.as_str(),
        seq: loaded[id].manifest.seq,
        parent: loaded[id].manifest.parent,
    })
}

/// Chain tip, plus each confirmed sibling the walk did not follow.
/// No confirmed chain: every loaded index.
fn live_indexes(loaded: &[Loaded]) -> Vec<usize> {
    let scanned = walk(snapshot_link(loaded), &confirmed_links(loaded));
    let mut tips: Vec<usize> = scanned.chain.last().copied().into_iter().collect();
    tips.extend(scanned.losing);
    if tips.is_empty() {
        (0..loaded.len()).collect()
    } else {
        tips
    }
}

fn live_ids(loaded: &[Loaded]) -> BTreeSet<&str> {
    let mut ids = BTreeSet::new();
    for index in live_indexes(loaded) {
        for entry in &loaded[index].manifest.entries {
            ids.insert(entry.jmap_id.as_str());
        }
    }
    ids
}

fn shared_parent(loaded: &[Loaded]) -> bool {
    let mut seen = BTreeSet::new();
    for item in loaded {
        if !item.confirmed {
            continue;
        }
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

fn ancestor_keys(loaded: &[Loaded]) -> BTreeSet<&str> {
    let Some(start) = newest_snapshot(loaded) else {
        return BTreeSet::new();
    };
    let mut keys = BTreeSet::new();
    let mut pending = vec![loaded[start].manifest.parent];
    let mut seen = BTreeSet::new();
    while let Some(parent) = pending.pop() {
        if !seen.insert(parent) {
            continue;
        }
        for item in loaded {
            if !item.confirmed || item.manifest.seq != parent {
                continue;
            }
            if keys.insert(item.key.as_str()) {
                pending.push(item.manifest.parent);
            }
        }
    }
    keys
}

fn off_chain(loaded: &[Loaded], chain: &[String]) -> bool {
    let ancestors = ancestor_keys(loaded);
    loaded.iter().any(|item| {
        item.confirmed
            && !ancestors.contains(item.key.as_str())
            && !chain.iter().any(|key| key == &item.key)
    })
}

/// Highest seq, then the lowest key. This manifest supplies `uidnext`.
fn visible_manifest(loaded: &[Loaded]) -> Option<&Loaded> {
    loaded.iter().min_by(|left, right| {
        right
            .manifest
            .seq
            .cmp(&left.manifest.seq)
            .then_with(|| left.key.cmp(&right.key))
    })
}

fn assign_uids(loaded: &[Loaded]) -> Vec<Entry> {
    let live = live_ids(loaded);
    let shared = shared_fork_ids(loaded);
    let mut order: Vec<usize> = (0..loaded.len()).collect();
    order.sort_by(|&left, &right| loaded[left].key.cmp(&loaded[right].key));
    let mut fields: BTreeMap<String, Entry> = BTreeMap::new();
    for index in order {
        let item = &loaded[index];
        for entry in &item.manifest.entries {
            if !live.contains(entry.jmap_id.as_str()) {
                continue;
            }
            match fields.get_mut(&entry.jmap_id) {
                None => {
                    fields.insert(entry.jmap_id.clone(), entry.clone());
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
    entries
}

fn view_uidnext(tip: Option<&Loaded>, entries: &[Entry]) -> Result<u32, Error> {
    let uidnext = tip.map_or(1, |item| item.manifest.uidnext);
    if entries.iter().any(|entry| entry.uid >= uidnext) {
        return Err(Error::invalid("uidnext"));
    }
    Ok(uidnext)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{read_chain, read_kept, reader_keeps, visible_view, RawManifest, VisibleView};
    use crate::error::ErrorKind;
    use crate::key::{hash16, manifest_key};
    use crate::manifest::{Entry, Kind, Manifest};
    use crate::test_state::state;

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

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

    fn ids(view: &VisibleView) -> Vec<(String, u32)> {
        view.entries
            .iter()
            .map(|entry| (entry.jmap_id.clone(), entry.uid))
            .collect()
    }

    #[test]
    fn stored_uids_stay_and_uidnext_stays_on_the_manifest() {
        let mut older = entry(10, "A");
        older.flags = vec!["\\Seen".to_string()];
        let mut newer = entry(10, "A");
        newer.flags = vec!["\\Flagged".to_string()];
        let mut snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![older], 12);
        snap.uidvalidity = 4;
        let mut stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(10, "A")], 12);
        stamp.uidvalidity = 4;
        let mut delta = manifest(3, 1, Kind::Delta, None, vec![newer, entry(11, "B")], 12);
        delta.uidvalidity = 4;
        let mut delta_stamp = manifest(
            4,
            3,
            Kind::Confirm,
            Some("s2"),
            vec![entry(10, "A"), entry(11, "B")],
            12,
        );
        delta_stamp.uidvalidity = 4;
        let items = vec![
            ("a".to_string(), snap),
            ("b".to_string(), stamp),
            ("c".to_string(), delta),
            ("d".to_string(), delta_stamp),
        ];
        let got = read_kept(items.clone()).unwrap();
        assert_eq!(got.view.entries[0].jmap_id, "A");
        assert_eq!(got.view.entries[0].uid, 10);
        assert_eq!(got.view.entries[0].flags, vec!["\\Flagged".to_string()]);
        assert_eq!(got.view.entries[1].jmap_id, "B");
        assert_eq!(got.view.entries[1].uid, 11);
        assert_eq!(got.view.uidnext, 12);
        assert_eq!(got.view.uidvalidity, 4);
        let again = read_kept(items).unwrap();
        assert_eq!(again.view.entries[0].uid, got.view.entries[0].uid);
        assert_eq!(again.view.entries[1].uid, got.view.entries[1].uid);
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
        assert_eq!(ids(&got), vec![("A".to_string(), 1), ("B".to_string(), 2)]);
        assert_eq!(got.uidvalidity, 1);
        assert_eq!(got.uidnext, 3);
    }

    #[test]
    fn a_newer_snapshot_omits_an_id_and_is_not_a_fork() {
        let older = manifest(
            1,
            0,
            Kind::Snapshot,
            Some("s1"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let older_stamp = manifest(
            2,
            1,
            Kind::Confirm,
            Some("s1"),
            vec![entry(1, "A"), entry(2, "B")],
            3,
        );
        let mut kept = entry(2, "B");
        kept.flags = vec!["\\Flagged".to_string()];
        let newer = manifest(3, 2, Kind::Snapshot, Some("s3"), vec![kept.clone()], 3);
        let newer_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![kept], 3);
        let got = view(&[
            raw(&older),
            raw(&older_stamp),
            raw(&newer),
            raw(&newer_stamp),
        ]);
        assert_eq!(ids(&got), vec![("B".to_string(), 2)]);
        assert_eq!(got.entries[0].flags, vec!["\\Flagged".to_string()]);
        assert!(!got.fork);
        assert_eq!(got.uidnext, 3);
        assert_eq!(got.uidvalidity, 1);
    }

    #[test]
    fn an_older_snapshot_id_is_absent() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let later = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "B")], 2);
        let later_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "B")], 2);
        let got = view(&[raw(&snap), raw(&later), raw(&later_stamp)]);
        assert!(!got.fork);
        assert_eq!(ids(&got), vec![("B".to_string(), 1)]);
        assert_eq!(got.seq, 3);
        assert_eq!(got.uidnext, 2);
    }

    #[test]
    fn a_newer_snapshot_drops_an_older_id() {
        let old = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "Z")], 2);
        let old_stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "Z")], 2);
        let snap = manifest(5, 2, Kind::Snapshot, Some("s5"), vec![entry(1, "A")], 2);
        let stamp = manifest(6, 5, Kind::Confirm, Some("s5"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&old), raw(&old_stamp), raw(&snap), raw(&stamp)]);
        assert_eq!(ids(&got), vec![("A".to_string(), 1)]);
        assert!(!got.fork);
        assert_eq!(got.uidnext, 2);
        assert_eq!(got.uidvalidity, 1);
    }

    #[test]
    fn a_later_confirmed_delta_omits_an_id_and_is_not_a_fork() {
        let snap = manifest(
            1,
            0,
            Kind::Snapshot,
            Some("s1"),
            vec![entry(1, "A"), entry(2, "B")],
            12,
        );
        let stamp = manifest(
            2,
            1,
            Kind::Confirm,
            Some("s1"),
            vec![entry(1, "A"), entry(2, "B")],
            12,
        );
        let delta = manifest(3, 1, Kind::Delta, None, vec![entry(2, "B")], 12);
        let delta_stamp = manifest(4, 3, Kind::Confirm, Some("s2"), vec![entry(2, "B")], 12);
        let got = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        assert_eq!(ids(&got), vec![("B".to_string(), 2)]);
        assert!(!got.fork);
        assert_eq!(got.uidnext, 12);
        assert_eq!(got.uidvalidity, 1);
    }

    #[test]
    fn a_later_confirmed_delta_with_no_entries_is_empty() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 4);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 4);
        let delta = manifest(3, 1, Kind::Delta, None, vec![], 4);
        let delta_stamp = manifest(4, 3, Kind::Confirm, Some("s2"), vec![], 4);
        let got = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        assert!(got.entries.is_empty());
        assert!(!got.fork);
        assert_eq!(got.uidnext, 4);
        assert_eq!(got.uidvalidity, 1);
    }

    #[test]
    fn invalid_and_incomplete_manifests_are_skipped() {
        let mut snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        snap.entries[0].blob = "ab".repeat(32);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let mut bad = raw(&snap);
        bad.body = b"{".to_vec();
        let got = view(&[bad, raw(&stamp)]);
        assert_eq!(ids(&got), vec![("A".to_string(), 1)]);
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
        assert_eq!(before.entries[0].uid, 1);
        assert_eq!(before.uidnext, 2);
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
        assert_eq!(kept.uid, 1);
        assert_eq!(added.uid, 2);
        assert_eq!(kept.flags, vec!["\\Seen".to_string()]);
        assert_eq!(next.uidnext, 3);
    }

    #[test]
    fn a_stored_uid_past_uidnext_is_invalid() {
        let higher = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "A")], 2);
        let higher_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "A")], 2);
        let before = view(&[raw(&higher), raw(&higher_stamp)]);
        assert_eq!(before.entries[0].uid, 1);
        assert_eq!(before.uidnext, 2);
        let lower = manifest(1, 0, Kind::Snapshot, Some("s0"), vec![entry(9, "A")], 10);
        let lower_stamp = manifest(2, 1, Kind::Confirm, Some("s0"), vec![entry(9, "A")], 10);
        let err = visible_view(
            "acct",
            "box",
            &[
                raw(&higher),
                raw(&higher_stamp),
                raw(&lower),
                raw(&lower_stamp),
            ],
            &sizes(),
        )
        .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        let again = view(&[raw(&higher), raw(&higher_stamp)]);
        assert_eq!(again.entries[0].uid, before.entries[0].uid);
    }

    #[test]
    fn stored_uid_is_the_wire_uid() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&snap), raw(&stamp)]);
        assert_eq!(got.entries[0].uid, 1);
        assert_eq!(got.uidnext, 2);
        assert_eq!(got.uidvalidity, 1);
    }

    #[test]
    fn a_parent_cycle_returns() {
        let high = manifest(5, 7, Kind::Snapshot, Some("s5"), vec![entry(1, "A")], 2);
        let mid = manifest(6, 5, Kind::Confirm, Some("s6"), vec![entry(1, "A")], 2);
        let low = manifest(7, 6, Kind::Confirm, Some("s7"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&high), raw(&mid), raw(&low)]);
        assert_eq!(ids(&got), vec![("A".to_string(), 1)]);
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
        assert_eq!(row.uid, 1);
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
        assert_eq!(ids(&got), vec![("A".to_string(), 1)]);
        assert_eq!(got.uidnext, 2);
    }

    #[test]
    fn read_kept_matches_the_chain_from_the_same_bodies() {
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
        let mut raws = vec![raw(&snap), raw(&stamp), raw(&delta)];
        raws.push(RawManifest {
            key: manifest_key("", "acct", "box", 9, "0123456789abcdef"),
            body: b"{".to_vec(),
        });
        let from_body = read_chain("acct", "box", &raws, &sizes()).unwrap();
        let kept = raws
            .iter()
            .filter_map(|item| {
                let manifest = Manifest::parse(&item.body).ok()?;
                reader_keeps("acct", "box", &item.key, &item.body, &manifest, &sizes())
                    .then_some((item.key.clone(), manifest))
            })
            .collect();
        let from_kept = read_kept(kept).unwrap();
        assert_eq!(from_body.view, from_kept.view);
        assert_eq!(from_body.tip, from_kept.tip);
    }
}
