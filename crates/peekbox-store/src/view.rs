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

/// Build the view. Invalid and incomplete manifests are skipped.
///
/// Manifests with `seq` lower than the start snapshot are not part of the view.
/// A confirm stamp shares its parent with the next data manifest. Fork counts
/// confirmed manifests, so that pair is not a fork.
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
    let loaded = load(account, mailbox, raws, blob_sizes);
    let start = newest_snapshot(&loaded);
    let start_seq = start.as_ref().map_or(0, |item| item.manifest.seq);
    let visible: Vec<Loaded> = loaded
        .into_iter()
        .filter(|item| item.manifest.seq >= start_seq)
        .collect();
    let confirmed: Vec<Loaded> = visible
        .iter()
        .filter(|item| item.confirmed)
        .cloned()
        .collect();
    let (tip, chain, walk_fork) = walk(start, &confirmed);
    let fork = walk_fork || shared_parent(&confirmed) || off_chain(&confirmed, &chain);
    let entries = assign_uids(&confirmed)?;
    let uidnext = view_uidnext(tip.as_ref(), &entries)?;
    Ok(VisibleView {
        seq: tip.map_or(0, |item| item.manifest.seq),
        uidvalidity: 1,
        uidnext,
        entries,
        fork,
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

fn accept(
    account: &str,
    mailbox: &str,
    raw: &RawManifest,
    blob_sizes: &BTreeMap<String, u64>,
) -> Option<Loaded> {
    let key = parse_manifest_key(&raw.key)?;
    if key.account != path_id(account) || key.mailbox != path_id(mailbox) {
        return None;
    }
    let manifest = Manifest::parse(&raw.body).ok()?;
    if manifest.account != account || manifest.mailbox != mailbox || manifest.seq != key.seq {
        return None;
    }
    let digest = sha256_hex(&raw.body);
    if !digest.starts_with(key.hash16) {
        return None;
    }
    if !is_complete(&manifest, blob_sizes) {
        return None;
    }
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
    let mut current = if let Some(start) = start {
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
        .filter(|item| {
            item.manifest.parent == current.manifest.seq
                && item.key != current.key
                && extends(&current.manifest, &item.manifest)
        })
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

fn extends(parent: &Manifest, child: &Manifest) -> bool {
    if child.uidvalidity != parent.uidvalidity && parent.seq != 0 {
        return false;
    }
    let mut known = BTreeMap::new();
    for entry in &parent.entries {
        known.insert(entry.jmap_id.as_str(), entry);
    }
    if !known
        .keys()
        .all(|id| child.entries.iter().any(|entry| entry.jmap_id == *id))
    {
        return false;
    }
    for entry in &child.entries {
        if let Some(prev) = known.get(entry.jmap_id.as_str()) {
            if entry.uid != prev.uid || entry.blob != prev.blob || entry.size != prev.size {
                return false;
            }
        }
    }
    let mut new_uids: Vec<u32> = child
        .entries
        .iter()
        .filter(|entry| !known.contains_key(entry.jmap_id.as_str()))
        .map(|entry| entry.uid)
        .collect();
    new_uids.sort_unstable();
    let mut expect = parent.uidnext;
    for uid in new_uids {
        if uid != expect {
            return false;
        }
        expect = match expect.checked_add(1) {
            Some(next) => next,
            None => return false,
        };
    }
    child.uidnext == expect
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

fn off_chain(confirmed: &[Loaded], chain: &[String]) -> bool {
    confirmed
        .iter()
        .any(|item| !chain.iter().any(|key| key == &item.key))
}

fn assign_uids(confirmed: &[Loaded]) -> Result<Vec<Entry>, Error> {
    let mut ordered = confirmed.to_vec();
    ordered.sort_by(|left, right| left.key.cmp(&right.key));
    let mut used = BTreeSet::new();
    let mut chosen: BTreeMap<String, Entry> = BTreeMap::new();
    for item in &ordered {
        for entry in &item.manifest.entries {
            if chosen.contains_key(&entry.jmap_id) {
                continue;
            }
            let uid = if used.contains(&entry.uid) {
                synth_uid(&entry.jmap_id, &used)?
            } else {
                entry.uid
            };
            used.insert(uid);
            let mut wire = entry.clone();
            wire.uid = uid;
            chosen.insert(entry.jmap_id.clone(), wire);
        }
    }
    let mut entries: Vec<Entry> = chosen.into_values().collect();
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
    use std::collections::BTreeMap;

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
        assert_eq!(ids(&got), vec![("A".to_string(), 1), ("B".to_string(), 2)]);
        assert_eq!(got.uidvalidity, 1);
        assert_eq!(got.uidnext, 3);
    }

    #[test]
    fn orphan_is_hidden_and_is_not_a_fork() {
        let snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        let later = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "B")], 2);
        let later_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "B")], 2);
        let got = view(&[raw(&snap), raw(&later), raw(&later_stamp)]);
        assert!(!got.fork);
        assert_eq!(ids(&got), vec![("B".to_string(), 1)]);
        assert_eq!(got.seq, 3);
    }

    #[test]
    fn seq_below_the_snapshot_does_not_change_uids() {
        let old = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "Z")], 2);
        let old_stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "Z")], 2);
        let snap = manifest(5, 1, Kind::Snapshot, Some("s5"), vec![entry(1, "A")], 2);
        let stamp = manifest(6, 5, Kind::Confirm, Some("s5"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&old), raw(&old_stamp), raw(&snap), raw(&stamp)]);
        assert_eq!(ids(&got), vec![("A".to_string(), 1)]);
        assert!(!ids(&got).iter().any(|(id, _)| id == "Z"));
    }

    #[test]
    fn incomplete_invalid_and_unconfirmed_are_skipped() {
        let mut snap = manifest(1, 0, Kind::Snapshot, Some("s1"), vec![entry(1, "A")], 2);
        snap.entries[0].blob = "ab".repeat(32);
        let stamp = manifest(2, 1, Kind::Confirm, Some("s1"), vec![entry(1, "A")], 2);
        let mut bad = raw(&snap);
        bad.body = b"{".to_vec();
        let got = view(&[bad, raw(&stamp)]);
        assert!(got.entries.is_empty());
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
    fn a_lower_key_can_change_a_wire_uid() {
        let higher = manifest(3, 0, Kind::Snapshot, Some("s3"), vec![entry(1, "A")], 2);
        let higher_stamp = manifest(4, 3, Kind::Confirm, Some("s3"), vec![entry(1, "A")], 2);
        let before = view(&[raw(&higher), raw(&higher_stamp)]);
        assert_eq!(ids(&before), vec![("A".to_string(), 1)]);
        let lower = manifest(3, 0, Kind::Snapshot, Some("s0"), vec![entry(1, "C")], 2);
        let lower_stamp = manifest(5, 3, Kind::Confirm, Some("s0"), vec![entry(1, "A")], 2);
        let both = view(&[
            raw(&higher),
            raw(&higher_stamp),
            raw(&lower),
            raw(&lower_stamp),
        ]);
        let low_key = raw(&lower).key;
        let high_key = raw(&higher).key;
        if low_key < high_key {
            let uid_a = both
                .entries
                .iter()
                .find(|entry| entry.jmap_id == "A")
                .map(|entry| entry.uid);
            assert_ne!(uid_a, Some(1));
        } else {
            let uid_c = both
                .entries
                .iter()
                .find(|entry| entry.jmap_id == "C")
                .map(|entry| entry.uid);
            assert_ne!(uid_c, Some(1));
        }
    }

    #[test]
    fn synth_uid_is_used_when_the_stored_uid_is_taken() {
        let synth_a = synth_uid("A", &std::collections::BTreeSet::new()).unwrap();
        let snap = manifest(
            1,
            0,
            Kind::Snapshot,
            Some("s1"),
            vec![entry(1, "X"), entry(synth_a, "Y")],
            synth_a + 1,
        );
        let stamp = manifest(
            2,
            1,
            Kind::Confirm,
            Some("s1"),
            vec![entry(1, "X"), entry(synth_a, "Y")],
            synth_a + 1,
        );
        let delta = manifest(3, 0, Kind::Delta, None, vec![entry(1, "A")], 2);
        let delta_stamp = manifest(4, 3, Kind::Confirm, Some("sA"), vec![entry(1, "A")], 2);
        let got = view(&[raw(&snap), raw(&stamp), raw(&delta), raw(&delta_stamp)]);
        let uid = got
            .entries
            .iter()
            .find(|entry| entry.jmap_id == "A")
            .unwrap()
            .uid;
        let mut taken = std::collections::BTreeSet::from([1, synth_a]);
        let expect = synth_uid("A", &taken).unwrap();
        taken.insert(expect);
        assert_eq!(uid, expect);
        assert!(got.fork);
    }
}
