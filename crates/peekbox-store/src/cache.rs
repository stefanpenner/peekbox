//! Mailbox read cache.
//! A list expires after the poll window. A manifest body stays. A verified blob size stays.
//! A list that started earlier keeps a newer key and does not move the window.

use std::collections::BTreeMap;
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(test)]
use std::sync::Arc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::catalog::MailboxList;
use crate::error::Error;
use crate::key::{parse_manifest_key, sha256_hex};
use crate::store::{ListedManifest, ReadStore};

/// Reader that reuses a list, a manifest body, and a verified blob size.
#[must_use]
pub struct Cached<S> {
    inner: S,
    poll_ms: u64,
    clock: Clock,
    state: Mutex<State>,
}

enum Clock {
    System(Instant),
    #[cfg(test)]
    Manual(Arc<AtomicU64>),
}

impl Clock {
    fn ms(&self) -> u64 {
        match self {
            Self::System(start) => u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
            #[cfg(test)]
            Self::Manual(now) => now.load(Ordering::Relaxed),
        }
    }
}

#[derive(Default)]
struct State {
    lists: BTreeMap<(String, String), ListHit>,
    bodies: BTreeMap<String, Vec<u8>>,
    blobs: BTreeMap<String, u64>,
}

struct ListHit {
    at_ms: u64,
    started_ms: u64,
    rows: Vec<ListedManifest>,
}

impl<S> Cached<S> {
    /// Process cache. `poll` is the list window.
    pub fn process(inner: S, poll: Duration) -> Self {
        Self {
            inner,
            poll_ms: poll_ms(poll),
            clock: Clock::System(Instant::now()),
            state: Mutex::new(State::default()),
        }
    }

    /// `now` is milliseconds. Tests advance `now`. The window is `poll`.
    #[cfg(test)]
    pub(crate) fn with_clock(inner: S, poll: Duration, now: Arc<AtomicU64>) -> Self {
        Self {
            inner,
            poll_ms: poll_ms(poll),
            clock: Clock::Manual(now),
            state: Mutex::new(State::default()),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known_list(&self, account: &str, mailbox: &str) -> Option<Vec<ListedManifest>> {
        let state = self.lock();
        let id = (account.to_string(), mailbox.to_string());
        let hit = state.lists.get(&id)?;
        if !fresh(hit, self.clock.ms(), self.poll_ms) {
            return None;
        }
        Some(hit.rows.clone())
    }

    fn keep_list(
        &self,
        account: &str,
        mailbox: &str,
        started_ms: u64,
        rows: Vec<ListedManifest>,
    ) -> Vec<ListedManifest> {
        let mut state = self.lock();
        let id = (account.to_string(), mailbox.to_string());
        let now = self.clock.ms();
        let next = note_list(state.lists.get(&id), started_ms, now, self.poll_ms, &rows);
        let rows = next.rows.clone();
        state.lists.insert(id, next);
        rows
    }

    fn forget_list(&self, key: &str) {
        let mut state = self.lock();
        state
            .lists
            .retain(|_id, hit| !hit.rows.iter().any(|row| row.key == key));
    }

    fn known_body(&self, key: &str) -> Option<Vec<u8>> {
        self.lock().bodies.get(key).cloned()
    }

    fn keep_body(&self, key: &str, body: Vec<u8>) -> Result<Option<Vec<u8>>, Error> {
        let mut state = self.lock();
        note_body(&mut state.bodies, key, body).map(Some)
    }

    fn known_size(&self, hash: &str) -> Option<u64> {
        self.lock().blobs.get(hash).copied()
    }

    fn keep_size(&self, hash: &str, size: u64) -> Result<u64, Error> {
        let mut state = self.lock();
        note_size(&mut state.blobs, hash, size)
    }
}

fn poll_ms(poll: Duration) -> u64 {
    u64::try_from(poll.as_millis()).unwrap_or(u64::MAX)
}

fn fresh(hit: &ListHit, now: u64, poll_ms: u64) -> bool {
    now.saturating_sub(hit.at_ms) < poll_ms
}

/// The open window unions both lists.
/// An earlier start, after the window, keeps the newer key and the old window time.
/// A later start replaces the rows.
fn note_list(
    hit: Option<&ListHit>,
    started_ms: u64,
    now: u64,
    poll_ms: u64,
    incoming: &[ListedManifest],
) -> ListHit {
    let Some(hit) = hit else {
        return ListHit {
            at_ms: now,
            started_ms,
            rows: incoming.to_vec(),
        };
    };
    if fresh(hit, now, poll_ms) || started_ms < hit.started_ms {
        return ListHit {
            at_ms: hit.at_ms,
            started_ms: hit.started_ms.max(started_ms),
            rows: merge_rows(&hit.rows, incoming),
        };
    }
    ListHit {
        at_ms: now,
        started_ms,
        rows: incoming.to_vec(),
    }
}

/// Keep every stored key. Add every key from this list. The same key keeps the later time.
fn merge_rows(kept: &[ListedManifest], incoming: &[ListedManifest]) -> Vec<ListedManifest> {
    let mut rows: Vec<ListedManifest> = Vec::with_capacity(kept.len() + incoming.len());
    for row in kept.iter().chain(incoming) {
        if let Some(found) = rows.iter_mut().find(|item| item.key == row.key) {
            if row.written_unix > found.written_unix {
                found.written_unix = row.written_unix;
            }
            continue;
        }
        rows.push(row.clone());
    }
    rows
}

fn body_matches(key: &str, body: &[u8]) -> bool {
    let Some(parsed) = parse_manifest_key(key) else {
        return false;
    };
    sha256_hex(body).starts_with(parsed.hash16)
}

fn note_body(
    bodies: &mut BTreeMap<String, Vec<u8>>,
    key: &str,
    body: Vec<u8>,
) -> Result<Vec<u8>, Error> {
    if let Some(old) = bodies.get(key) {
        if old != &body {
            return Err(Error::conflict("manifest body differs"));
        }
        return Ok(old.clone());
    }
    if body_matches(key, &body) {
        bodies.insert(key.to_string(), body.clone());
    }
    Ok(body)
}

fn note_size(blobs: &mut BTreeMap<String, u64>, hash: &str, size: u64) -> Result<u64, Error> {
    if let Some(old) = blobs.get(hash).copied() {
        if old != size {
            return Err(Error::conflict("blob head mismatch"));
        }
        return Ok(old);
    }
    blobs.insert(hash.to_string(), size);
    Ok(size)
}

impl<S: ReadStore> ReadStore for Cached<S> {
    fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
        Ok(self
            .list_manifest_meta(account, mailbox)?
            .into_iter()
            .map(|row| row.key)
            .collect())
    }

    fn list_manifest_meta(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<ListedManifest>, Error> {
        if let Some(rows) = self.known_list(account, mailbox) {
            return Ok(rows);
        }

        let started_ms = self.clock.ms();
        let rows = self.inner.list_manifest_meta(account, mailbox)?;
        Ok(self.keep_list(account, mailbox, started_ms, rows))
    }

    fn note_fork(&self, account: &str, mailbox: &str, fork: bool) {
        self.inner.note_fork(account, mailbox, fork);
    }

    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        if let Some(body) = self.known_body(key) {
            return Ok(Some(body));
        }

        let Some(body) = self.inner.load_manifest(key)? else {
            self.forget_list(key);
            return Ok(None);
        };
        self.keep_body(key, body)
    }

    fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
        if let Some(size) = self.known_size(hash) {
            return Ok(Some(size));
        }

        let Some(size) = self.inner.head_blob(hash)? else {
            return Ok(None);
        };
        self.keep_size(hash, size).map(Some)
    }

    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
        self.inner.get_blob(hash)
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
        self.inner.load_mailbox_list(account)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, OnceLock, PoisonError};
    use std::time::Duration;

    use super::{note_body, note_size, Cached};
    use crate::commit::MailIn;
    use crate::error::{Error, ErrorKind};
    use crate::key::{self, blob_key, manifest_key};
    use crate::manifest::{Entry, Kind, Manifest};
    use crate::memory::MemoryStore;
    use crate::policy::Policy;
    use crate::store::{read_mailbox, CommitStore, ListedManifest, ReadStore};
    use crate::test_state::state;
    use crate::view::VisibleView;

    const POLL: Duration = Duration::from_secs(30);
    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    #[derive(Clone)]
    struct Counting {
        inner: MemoryStore,
        lists: Arc<AtomicUsize>,
        gets: Arc<Mutex<Vec<String>>>,
        heads: Arc<Mutex<Vec<String>>>,
    }

    impl Counting {
        fn new(inner: MemoryStore) -> Self {
            Self {
                inner,
                lists: Arc::new(AtomicUsize::new(0)),
                gets: Arc::new(Mutex::new(Vec::new())),
                heads: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn lists(&self) -> usize {
            self.lists.load(Ordering::Relaxed)
        }

        fn gets(&self) -> Vec<String> {
            self.gets
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn heads(&self) -> Vec<String> {
            self.heads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl ReadStore for Counting {
        fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
            self.lists.fetch_add(1, Ordering::Relaxed);
            self.inner.list_manifests(account, mailbox)
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
            self.gets
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(key.to_string());
            self.inner.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
            self.heads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(hash.to_string());
            self.inner.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
            self.inner.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<crate::catalog::MailboxList, Error> {
            self.inner.load_mailbox_list(account)
        }
    }

    fn wide() -> Policy {
        Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 100,
            max_pin_secs: 10,
        }
    }

    fn mail(id: &str, body: &[u8]) -> MailIn {
        MailIn {
            jmap_id: id.to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            body: body.to_vec(),
        }
    }

    fn commit(store: &MemoryStore, mailbox: &str, id: &str, body: &[u8], email: &str) {
        let _ = store
            .commit_mailbox("acct", mailbox, &[mail(id, body)], &state(email))
            .unwrap();
    }

    fn clock() -> Arc<AtomicU64> {
        Arc::new(AtomicU64::new(0))
    }

    fn advance(now: &AtomicU64) {
        advance_by(now, POLL);
    }

    fn advance_by(now: &AtomicU64, poll: Duration) {
        let step = u64::try_from(poll.as_millis()).unwrap();
        now.fetch_add(step, Ordering::Relaxed);
    }

    fn open(store: MemoryStore, now: Arc<AtomicU64>) -> (Cached<Counting>, Counting) {
        let counting = Counting::new(store);
        let cached = Cached::with_clock(counting.clone(), POLL, Arc::clone(&now));
        (cached, counting)
    }

    fn prepared() -> (MemoryStore, Arc<AtomicU64>, Cached<Counting>, Counting) {
        let store = MemoryStore::new("");
        store.set_policy(wide()).unwrap();
        commit(&store, "box", "A", b"hello", "s1");
        let now = clock();
        let (cached, counts) = open(store.clone(), Arc::clone(&now));
        (store, now, cached, counts)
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

    fn manifest(seq: u64, parent: u64, entries: Vec<Entry>, uidnext: u32) -> Manifest {
        Manifest {
            v: 1,
            seq,
            parent,
            kind: Kind::Confirm,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext,
            jmap_state: Some(state("s1")),
            entries,
        }
    }

    fn plant(store: &MemoryStore, manifest: &Manifest) {
        let body = manifest.canonical().unwrap();
        let key = manifest_key("", "acct", "box", manifest.seq, &key::hash16(&body));
        store.plant(&key, &body);
    }

    fn ids(view: &VisibleView) -> Vec<String> {
        view.entries.iter().map(|row| row.jmap_id.clone()).collect()
    }

    fn listed(key: &str) -> ListedManifest {
        ListedManifest {
            key: key.to_string(),
            written_unix: None,
        }
    }

    fn stored_keys<S>(cached: &Cached<S>, account: &str, mailbox: &str) -> Vec<String> {
        let id = (account.to_string(), mailbox.to_string());
        cached
            .lock()
            .lists
            .get(&id)
            .map(|hit| hit.rows.iter().map(|row| row.key.clone()).collect())
            .unwrap_or_default()
    }

    struct ClockJump {
        now: Arc<AtomicU64>,
        calls: AtomicUsize,
        inner: MemoryStore,
        peer: Arc<OnceLock<Cached<Arc<ClockJump>>>>,
    }

    impl ReadStore for Arc<ClockJump> {
        fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
            self.inner.list_manifests(account, mailbox)
        }

        fn list_manifest_meta(
            &self,
            account: &str,
            mailbox: &str,
        ) -> Result<Vec<ListedManifest>, Error> {
            if self.calls.fetch_add(1, Ordering::Relaxed) > 0 {
                return Ok(vec![listed("new")]);
            }
            self.now.store(10, Ordering::Relaxed);
            let Some(cached) = self.peer.get() else {
                panic!("peer cache");
            };
            let _ = cached.list_manifest_meta(account, mailbox)?;
            advance(&self.now);
            Ok(vec![listed("old")])
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
            self.inner.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
            self.inner.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
            self.inner.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<crate::catalog::MailboxList, Error> {
            self.inner.load_mailbox_list(account)
        }
    }

    #[test]
    fn a_newer_list_stays_when_an_older_list_was_stored_first() {
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, clock());
        let _ = cached.keep_list("acct", "box", 0, vec![listed("old")]);
        let got = cached.keep_list("acct", "box", 10, vec![listed("old"), listed("new")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["old", "new"]);
    }

    #[test]
    fn a_later_older_list_does_not_erase_a_newer_key() {
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, clock());
        let _ = cached.keep_list("acct", "box", 10, vec![listed("old"), listed("new")]);
        let got = cached.keep_list("acct", "box", 0, vec![listed("old")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["old", "new"]);
        let stored = cached.known_list("acct", "box").unwrap();
        assert!(stored.iter().any(|row| row.key == "new"));
    }

    #[test]
    fn a_late_older_list_keeps_a_newer_key_after_the_window() {
        let now = clock();
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, Arc::clone(&now));
        let _ = cached.keep_list("acct", "box", 20, vec![listed("new")]);
        advance(&now);
        let got = cached.keep_list("acct", "box", 0, vec![listed("old")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["new", "old"]);
        assert!(stored_keys(&cached, "acct", "box").contains(&"new".to_string()));
        assert!(cached.known_list("acct", "box").is_none());
    }

    #[test]
    fn a_later_list_after_the_window_drops_a_deleted_key() {
        let now = clock();
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, Arc::clone(&now));
        let _ = cached.keep_list("acct", "box", 0, vec![listed("keep"), listed("gone")]);
        advance(&now);
        let got = cached.keep_list("acct", "box", 1, vec![listed("keep")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["keep"]);
        assert!(!stored_keys(&cached, "acct", "box").contains(&"gone".to_string()));
        let fresh_rows = cached.known_list("acct", "box").unwrap();
        assert!(fresh_rows.iter().all(|row| row.key != "gone"));
    }

    #[test]
    fn an_open_window_keeps_a_key_a_later_list_omits() {
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, clock());
        let _ = cached.keep_list("acct", "box", 0, vec![listed("keep"), listed("stay")]);
        let got = cached.keep_list("acct", "box", 5, vec![listed("keep")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["keep", "stay"]);
    }

    #[test]
    fn a_list_between_two_starts_keeps_the_newer_key_after_the_window() {
        let now = clock();
        let cached = Cached::with_clock(MemoryStore::new(""), POLL, Arc::clone(&now));
        let _ = cached.keep_list("acct", "box", 0, vec![listed("old")]);
        let _ = cached.keep_list("acct", "box", 10, vec![listed("old"), listed("new")]);
        advance(&now);
        let got = cached.keep_list("acct", "box", 5, vec![listed("old")]);
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["old", "new"]);
        assert!(stored_keys(&cached, "acct", "box").contains(&"new".to_string()));
        assert!(cached.known_list("acct", "box").is_none());
    }

    #[test]
    fn a_slow_list_uses_the_start_time_from_before_the_list() {
        let now = clock();
        let peer = Arc::new(OnceLock::new());
        let jump = Arc::new(ClockJump {
            now: Arc::clone(&now),
            calls: AtomicUsize::new(0),
            inner: MemoryStore::new(""),
            peer: Arc::clone(&peer),
        });
        let cached = Cached::with_clock(Arc::clone(&jump), POLL, Arc::clone(&now));
        assert!(peer.set(cached).is_ok());
        let Some(cached) = peer.get() else {
            panic!("peer cache");
        };
        let got = cached.list_manifest_meta("acct", "box").unwrap();
        let keys: Vec<_> = got.iter().map(|row| row.key.as_str()).collect();
        assert_eq!(keys, ["new", "old"]);
        assert!(stored_keys(cached, "acct", "box").contains(&"new".to_string()));
        assert!(cached.known_list("acct", "box").is_none());
    }

    #[test]
    fn a_one_second_window_sees_a_new_key() {
        let store = MemoryStore::new("");
        store.set_policy(wide()).unwrap();
        commit(&store, "box", "A", b"hello", "s1");
        let now = clock();
        let poll = Duration::from_secs(1);
        let cached = Cached::with_clock(Counting::new(store.clone()), poll, Arc::clone(&now));
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        commit(&store, "box", "B", b"world", "s2");
        let hidden = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(ids(&hidden), vec!["A".to_string()]);
        advance_by(&now, poll);
        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        let plain = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(second, plain);
        assert_eq!(ids(&second), vec!["A".to_string(), "B".to_string()]);
        assert_eq!(second.entries[0].uid, first.entries[0].uid);
        assert_eq!(second.uidnext, plain.uidnext);
    }

    #[test]
    fn a_second_read_of_the_same_mailbox_does_not_list_get_or_head() {
        let (store, _now, cached, counts) = prepared();
        let plain = read_mailbox(&store, "acct", "box", None).unwrap();
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(first, plain);
        assert_eq!(first.entries[0].uid, 1);
        assert_eq!(first.uidnext, plain.uidnext);
        assert!(counts.lists() >= 1);
        assert!(!counts.gets().is_empty());
        assert!(!counts.heads().is_empty());
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(second, first);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.gets().len(), gets);
        assert_eq!(counts.heads().len(), heads);
    }

    #[test]
    fn a_poll_lists_once_and_skips_loaded_keys() {
        let (store, now, cached, counts) = prepared();
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        advance(&now);
        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(second, first);
        assert_eq!(second, read_mailbox(&store, "acct", "box", None).unwrap());
        assert_eq!(counts.lists(), lists + 1);
        assert_eq!(counts.gets().len(), gets);
        assert_eq!(counts.heads().len(), heads);
    }

    #[test]
    fn a_new_key_after_the_poll_is_loaded_and_a_new_blob_is_headed_once() {
        let (store, now, cached, counts) = prepared();
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        let old: BTreeSet<_> = store
            .list_manifests("acct", "box")
            .unwrap()
            .into_iter()
            .collect();
        commit(&store, "box", "B", b"world", "s2");
        let all: BTreeSet<_> = store
            .list_manifests("acct", "box")
            .unwrap()
            .into_iter()
            .collect();
        let new_keys = all.difference(&old).count();
        assert!(new_keys >= 1);
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        advance(&now);
        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        let plain = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(second, plain);
        assert_eq!(
            second
                .entries
                .iter()
                .find(|row| row.jmap_id == "A")
                .unwrap()
                .uid,
            first.entries[0].uid
        );
        assert_eq!(counts.lists(), lists + 1);
        assert_eq!(counts.gets().len(), gets + new_keys);
        assert_eq!(counts.heads().len(), heads + 1);
        assert_eq!(
            counts.heads().last().map(String::as_str),
            Some(key::sha256_hex(b"world").as_str())
        );
    }

    #[test]
    fn a_missing_blob_is_headed_again() {
        let (store, _now, cached, counts) = prepared();
        commit(&store, "box", "B", b"world", "s2");
        let missing = key::sha256_hex(b"world");
        store.hide_key(&blob_key("", &missing));
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(ids(&first), vec!["A".to_string()]);
        let missing_heads = counts
            .heads()
            .iter()
            .filter(|hash| *hash == &missing)
            .count();
        assert!(missing_heads >= 1);
        let heads = counts.heads().len();

        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(second, first);
        let extra = &counts.heads()[heads..];
        assert!(!extra.is_empty());
        assert!(extra.iter().all(|hash| hash == &missing));
        assert_eq!(extra.len(), missing_heads);
    }

    #[test]
    fn a_short_manifest_body_is_read_again() {
        let (_store, _now, cached, counts) = prepared();
        let bad = manifest_key("", "acct", "box", 9, "0123456789abcdef");
        counts.inner.plant(&bad, b"{");
        let _ = read_mailbox(&cached, "acct", "box", None).unwrap();
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        let _ = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(counts.gets()[gets..], [bad]);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.heads().len(), heads);
    }

    #[test]
    fn a_changed_manifest_body_stays_the_cached_body() {
        let (store, _now, cached, counts) = prepared();
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        let key = counts.gets()[0].clone();
        store.plant(&key, b"mutated");
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(second, first);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.gets().len(), gets);
        assert_eq!(counts.heads().len(), heads);
    }

    #[test]
    fn a_different_body_for_the_same_key_is_a_conflict() {
        let body = b"manifest-body";
        let key = manifest_key("", "acct", "box", 1, &key::hash16(body));
        let mut bodies = BTreeMap::new();
        assert_eq!(note_body(&mut bodies, &key, body.to_vec()).unwrap(), body);
        let err = note_body(&mut bodies, &key, b"other".to_vec()).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert_eq!(err.detail(), "manifest body differs");
        assert_eq!(bodies.get(&key).map(Vec::as_slice), Some(body.as_slice()));

        let mut empty = BTreeMap::new();
        assert_eq!(note_body(&mut empty, &key, b"{".to_vec()).unwrap(), b"{");
        assert!(empty.get(&key).is_none());
    }

    #[test]
    fn a_different_blob_size_is_a_conflict_and_a_miss_is_not_kept() {
        let mut blobs = BTreeMap::new();
        assert_eq!(note_size(&mut blobs, HELLO, 5).unwrap(), 5);
        let err = note_size(&mut blobs, HELLO, 4).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert_eq!(err.detail(), "blob head mismatch");
        assert_eq!(blobs.get(HELLO), Some(&5));
    }

    #[test]
    fn an_admin_body_is_not_cached() {
        let (store, _now, cached, _counts) = prepared();
        let key = key::admin_prune_key("", "acct", "box");
        store.plant(&key, b"{\"pruned_total\":1}");
        assert_eq!(
            cached.load_manifest(&key).unwrap().unwrap(),
            b"{\"pruned_total\":1}"
        );
        store.plant(&key, b"{\"pruned_total\":2}");
        assert_eq!(
            cached.load_manifest(&key).unwrap().unwrap(),
            b"{\"pruned_total\":2}"
        );
    }

    #[test]
    fn a_second_mailbox_is_still_listed() {
        let (store, _now, cached, counts) = prepared();
        commit(&store, "other", "C", b"other", "s2");
        let _ = read_mailbox(&cached, "acct", "box", None).unwrap();
        let lists = counts.lists();
        let _ = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(counts.lists(), lists);
        let _ = read_mailbox(&cached, "acct", "other", None).unwrap();
        assert_eq!(counts.lists(), lists + 1);
    }

    #[test]
    fn a_missing_manifest_get_still_lists_again() {
        let (store, _now, cached, counts) = prepared();
        let key = store.list_manifests("acct", "box").unwrap().remove(0);
        store.miss_once(&key);
        let view = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(counts.lists(), 2);
    }

    #[test]
    fn a_pin_still_rejects_a_missing_id() {
        let (store, _now, cached, _counts) = prepared();
        commit(&store, "box", "B", b"world", "s2");
        let mut pin = BTreeSet::new();
        pin.insert("A".to_string());
        pin.insert("missing".to_string());
        let err = read_mailbox(&cached, "acct", "box", Some(&pin)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Shrunk);
        assert!(pin.contains("A") && pin.contains("missing"));
        let view = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(ids(&view), vec!["A".to_string(), "B".to_string()]);
        assert_eq!(
            view.uidnext,
            read_mailbox(&store, "acct", "box", None).unwrap().uidnext
        );
    }

    #[test]
    fn a_fork_stays_visible() {
        let store = MemoryStore::new("");
        store.plant(&blob_key("", HELLO), b"hello");
        let snap = Manifest {
            kind: Kind::Snapshot,
            ..manifest(1, 0, vec![entry(1, "A")], 2)
        };
        plant(&store, &snap);
        plant(&store, &manifest(2, 1, vec![entry(1, "A")], 2));
        plant(&store, &manifest(3, 1, vec![entry(1, "A")], 2));
        let (cached, counts) = open(store.clone(), clock());
        let plain = read_mailbox(&store, "acct", "box", None).unwrap();
        assert!(plain.fork);
        let first = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(first, plain);
        let lists = counts.lists();
        let gets = counts.gets().len();
        let heads = counts.heads().len();

        let second = read_mailbox(&cached, "acct", "box", None).unwrap();
        assert_eq!(second, first);
        assert!(second.fork);
        assert_eq!(second.entries[0].uid, plain.entries[0].uid);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.gets().len(), gets);
        assert_eq!(counts.heads().len(), heads);
    }
}
