//! In-memory backend. It can fail a put, drop a response, hide a key, and delay a lower key.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};

use bytes::Bytes;

use crate::bucket::{Bucket, Meta};
use crate::catalog::{self, ContactIn, MailboxList, MailboxRow};
use crate::commit::{self, CommitAck, MailIn};
use crate::error::Error;
use crate::key::{self, may_prune};
use crate::manifest::{is_complete, JmapState, Manifest};
use crate::policy::Policy;
use crate::resume::{sync_state, Resume, ResumeRow};
use crate::store::{CommitStore, ListedManifest, ReadStore};

#[derive(Clone, Debug)]
struct Object {
    body: Bytes,
    written_unix: u64,
    hidden: bool,
}

struct Inner {
    objects: BTreeMap<String, Object>,
    locks: BTreeSet<String>,
    now: u64,
    policy: Policy,
    fail_after: Option<u32>,
    drop_remaining: u32,
    /// Body left by a lost put. The next get of that key resolves the drop.
    lost_puts: BTreeMap<String, Bytes>,
    fail_pointer: bool,
    hide_new: bool,
    resolved_drops: u32,
    miss_once: BTreeSet<String>,
    deleted: Vec<String>,
}

/// Process-local store with fault switches.
#[derive(Clone)]
pub struct MemoryStore {
    prefix: String,
    inner: Arc<Mutex<Inner>>,
}

/// Held account lock. Drop releases it.
pub struct AccountGuard {
    inner: Arc<Mutex<Inner>>,
    account: String,
}

impl Drop for AccountGuard {
    fn drop(&mut self) {
        let mut guard = lock_inner(&self.inner);
        guard.locks.remove(&self.account);
    }
}

impl MemoryStore {
    /// Empty store. `prefix` has no leading or trailing slash.
    #[must_use]
    pub fn new(prefix: &str) -> Self {
        Self {
            prefix: prefix.trim_matches('/').to_string(),
            inner: Arc::new(Mutex::new(Inner {
                objects: BTreeMap::new(),
                locks: BTreeSet::new(),
                now: 0,
                policy: Policy::standard(),
                fail_after: None,
                drop_remaining: 0,
                lost_puts: BTreeMap::new(),
                fail_pointer: false,
                hide_new: false,
                resolved_drops: 0,
                miss_once: BTreeSet::new(),
                deleted: Vec::new(),
            })),
        }
    }

    /// Set the clock used for compact and prune.
    pub fn set_now(&self, now: u64) {
        lock_inner(&self.inner).now = now;
    }

    /// Replace compact and prune limits.
    ///
    /// # Errors
    ///
    /// Returns invalid when retention is not greater than the pin age.
    pub fn set_policy(&self, policy: Policy) -> Result<(), Error> {
        policy.check()?;
        lock_inner(&self.inner).policy = policy;
        Ok(())
    }

    /// The next `successes` puts work. The following put fails and stores nothing.
    pub fn fail_after(&self, successes: u32) {
        lock_inner(&self.inner).fail_after = Some(successes);
    }

    /// The next put stores the body and returns a lost response.
    ///
    /// A later read of that same body counts one resolved drop. A put that does
    /// not keep the body does not count and does not return success.
    pub fn drop_next_put(&self) {
        lock_inner(&self.inner).drop_remaining = 1;
    }

    /// Pointer puts fail and store nothing.
    pub fn fail_pointers(&self, on: bool) {
        lock_inner(&self.inner).fail_pointer = on;
    }

    /// New puts stay hidden from readers until [`Self::flush`].
    pub fn hide_puts(&self, on: bool) {
        lock_inner(&self.inner).hide_new = on;
    }

    /// Reveal every hidden key.
    pub fn flush(&self) {
        let mut guard = lock_inner(&self.inner);
        for object in guard.objects.values_mut() {
            object.hidden = false;
        }
        guard.hide_new = false;
    }

    /// Hide one existing key from readers.
    pub fn hide_key(&self, key: &str) {
        if let Some(object) = lock_inner(&self.inner).objects.get_mut(key) {
            object.hidden = true;
        }
    }

    /// The next reader get of `key` returns not-found. The list still returns the key.
    pub fn miss_once(&self, key: &str) {
        lock_inner(&self.inner).miss_once.insert(key.to_string());
    }

    /// Insert a body. A hidden-put switch applies.
    pub fn plant(&self, key: &str, body: &[u8]) {
        let mut guard = lock_inner(&self.inner);
        let hidden = guard.hide_new;
        let now = guard.now;
        guard.objects.insert(
            key.to_string(),
            Object {
                body: Bytes::copy_from_slice(body),
                written_unix: now,
                hidden,
            },
        );
    }

    /// How many lost puts a later read of the same body has resolved.
    #[must_use]
    pub fn resolved_drops(&self) -> u32 {
        lock_inner(&self.inner).resolved_drops
    }

    /// Keys deleted by prune.
    #[must_use]
    pub fn deleted_keys(&self) -> Vec<String> {
        lock_inner(&self.inner).deleted.clone()
    }

    /// Every stored key.
    #[must_use]
    pub fn object_keys(&self) -> Vec<String> {
        lock_inner(&self.inner).objects.keys().cloned().collect()
    }

    /// Reader-visible keys in list order.
    #[must_use]
    pub fn reader_keys(&self) -> Vec<String> {
        lock_inner(&self.inner)
            .objects
            .iter()
            .filter(|(_key, object)| !object.hidden)
            .map(|(key, _object)| key.clone())
            .collect()
    }

    /// Hold the account lock until the guard is dropped.
    ///
    /// # Errors
    ///
    /// Returns lock-busy when this account is already held.
    pub fn hold(&self, account: &str) -> Result<AccountGuard, Error> {
        let mut guard = lock_inner(&self.inner);
        if !guard.locks.insert(account.to_string()) {
            return Err(Error::lock_busy(account));
        }
        drop(guard);
        Ok(AccountGuard {
            inner: Arc::clone(&self.inner),
            account: account.to_string(),
        })
    }

    /// Resume tokens for one account.
    ///
    /// # Errors
    ///
    /// Returns an io error when a manifest cannot be read.
    pub fn sync_state(&self, account: &str) -> Result<Resume, Error> {
        let mut rows = mail_rows(self, account)?;
        for head in catalog::resume_heads(self, &self.prefix, account)? {
            if !head.complete {
                continue;
            }
            rows.push(ResumeRow {
                tree: head_tree(&head.key).to_string(),
                key: head.key.clone(),
                seq: head.seq,
                parent: head.parent,
                kind: head.kind,
                jmap_state: head.jmap_state,
                written_unix: object_time(self, &head.key),
            });
        }
        sync_state(&rows)
    }
}

impl ReadStore for MemoryStore {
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
        let prefix = key::manifest_prefix(&self.prefix, account, mailbox);
        Ok(reader_rows(&lock_inner(&self.inner), &prefix))
    }

    fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
        Ok(reader_get(&mut lock_inner(&self.inner), key).map(|body| body.to_vec()))
    }

    fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
        let key = key::blob_key(&self.prefix, hash);
        Ok(reader_get(&mut lock_inner(&self.inner), &key).map(|body| body.len() as u64))
    }

    fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
        let key = key::blob_key(&self.prefix, hash);
        Ok(reader_get(&mut lock_inner(&self.inner), &key).map(|body| body.to_vec()))
    }

    fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, Error> {
        catalog::load_mailbox_list(self, account)
    }
}

impl CommitStore for MemoryStore {
    fn put_blob(&self, bytes: &[u8]) -> Result<String, Error> {
        let hash = key::sha256_hex(bytes);
        let object_key = key::blob_key(&self.prefix, &hash);
        let size = u64::try_from(bytes.len()).map_err(|_| Error::invalid("blob size"))?;
        commit::head_then_put(self, &object_key, bytes, size, "blob size differs")?;
        Ok(hash)
    }

    fn commit_mailbox(
        &self,
        account: &str,
        mailbox: &str,
        incoming: &[MailIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.hold(account)?;
        commit::mailbox(self, account, mailbox, incoming, state)
    }

    fn commit_mailbox_list(
        &self,
        account: &str,
        rows: &[MailboxRow],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.hold(account)?;
        catalog::commit_mailbox_list(self, account, rows, state)
    }

    fn commit_contacts(
        &self,
        account: &str,
        rows: &[ContactIn],
        state: &JmapState,
    ) -> Result<CommitAck, Error> {
        let _guard = self.hold(account)?;
        catalog::commit_contacts(self, account, rows, state)
    }

    fn prune_manifests(&self, account: &str, mailbox: &str) -> Result<u64, Error> {
        let _guard = self.hold(account)?;
        commit::prune(self, account, mailbox)
    }
}

impl Bucket for MemoryStore {
    fn prefix(&self) -> &str {
        &self.prefix
    }

    fn list_meta(&self, prefix: &str) -> Result<Vec<Meta>, Error> {
        let guard = lock_inner(&self.inner);
        Ok(guard
            .objects
            .iter()
            .filter(|(key, _object)| under(prefix, key))
            .map(|(key, object)| Meta {
                key: key.clone(),
                written_unix: object.written_unix,
            })
            .collect())
    }

    fn get(&self, key: &str) -> Result<Option<Bytes>, Error> {
        let mut guard = lock_inner(&self.inner);
        if let Some(expected) = guard.lost_puts.remove(key) {
            if guard
                .objects
                .get(key)
                .is_some_and(|object| object.body == expected)
            {
                guard.resolved_drops += 1;
            }
        }
        Ok(guard.objects.get(key).map(|object| object.body.clone()))
    }

    fn head(&self, key: &str) -> Result<Option<u64>, Error> {
        Ok(lock_inner(&self.inner)
            .objects
            .get(key)
            .map(|object| object.body.len() as u64))
    }

    fn put(&self, key: &str, body: &[u8], replace: bool) -> Result<(), Error> {
        if key.contains("pull.json") || key.contains("/state/") {
            return Err(Error::invalid("pull state file"));
        }
        let mut guard = lock_inner(&self.inner);
        if guard.fail_pointer && is_pointer_key(key) {
            return Err(Error::io("pointer put failed"));
        }
        if let Some(left) = guard.fail_after {
            if left == 0 {
                guard.fail_after = None;
                return Err(Error::io("put failed"));
            }
            guard.fail_after = Some(left - 1);
        }
        if let Some(old) = guard.objects.get(key) {
            if old.body.as_ref() != body && !replace {
                return Err(Error::conflict("object body differs"));
            }
        }
        let hidden = guard.hide_new;
        let now = guard.now;
        guard.objects.insert(
            key.to_string(),
            Object {
                body: Bytes::copy_from_slice(body),
                written_unix: now,
                hidden,
            },
        );
        if guard.drop_remaining > 0 {
            guard.drop_remaining -= 1;
            if guard
                .objects
                .get(key)
                .is_some_and(|object| object.body.as_ref() == body)
            {
                guard
                    .lost_puts
                    .insert(key.to_string(), Bytes::copy_from_slice(body));
            }
            return Err(Error::io("lost put"));
        }
        Ok(())
    }

    fn delete_manifest(&self, key: &str) -> Result<(), Error> {
        if !may_prune(key) {
            return Err(Error::invalid("refuse delete"));
        }
        let mut guard = lock_inner(&self.inner);
        guard.objects.remove(key);
        guard.deleted.push(key.to_string());
        Ok(())
    }

    fn now(&self) -> u64 {
        lock_inner(&self.inner).now
    }

    fn policy(&self) -> Policy {
        lock_inner(&self.inner).policy.clone()
    }
}

fn lock_inner(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn under(prefix: &str, key: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    key.strip_prefix(prefix)
        .is_some_and(|rest| rest.starts_with('/'))
}

fn is_pointer_key(key: &str) -> bool {
    key.split('/').any(|part| part == "pointers") || key.rsplit('/').next() == Some("pointer")
}

fn reader_rows(guard: &Inner, prefix: &str) -> Vec<ListedManifest> {
    guard
        .objects
        .iter()
        .filter(|(key, object)| !object.hidden && under(prefix, key))
        .map(|(key, object)| ListedManifest {
            key: key.clone(),
            written_unix: Some(object.written_unix),
        })
        .collect()
}

fn object_time(store: &MemoryStore, key: &str) -> u64 {
    lock_inner(&store.inner)
        .objects
        .get(key)
        .map_or(0, |object| object.written_unix)
}

/// Tree name from the snapshot tail `{tree}/{account}/snapshots/{file}`.
///
/// The account id `mailboxes` is not the mailbox-list tree.
fn head_tree(key: &str) -> &'static str {
    let Some((head, _file)) = key.rsplit_once('/') else {
        return "contacts";
    };
    let Some((head, snapshots)) = head.rsplit_once('/') else {
        return "contacts";
    };
    if snapshots != "snapshots" {
        return "contacts";
    }
    let Some((head, _account)) = head.rsplit_once('/') else {
        return "contacts";
    };
    let tree = head.rsplit_once('/').map_or(head, |(_, tree)| tree);
    if tree == "mailboxes" {
        "mailboxes"
    } else {
        "contacts"
    }
}

fn reader_get(guard: &mut Inner, key: &str) -> Option<Bytes> {
    if guard.miss_once.remove(key) {
        return None;
    }
    let object = guard.objects.get(key)?;
    if object.hidden {
        return None;
    }
    Some(object.body.clone())
}

fn mail_rows(store: &MemoryStore, account: &str) -> Result<Vec<ResumeRow>, Error> {
    let prefix = key::account_manifest_prefix(&store.prefix, account);
    let metas = store.list_meta(&prefix)?;
    let mut rows = Vec::new();
    for meta in metas {
        let Some(body) = store.get(&meta.key)? else {
            continue;
        };
        let Ok(manifest) = Manifest::parse(&body) else {
            continue;
        };
        let Some(parsed) = key::parse_manifest_key(&meta.key) else {
            continue;
        };
        if parsed.account != key::path_id(account)
            || manifest.account != account
            || parsed.mailbox != key::path_id(&manifest.mailbox)
            || parsed.seq != manifest.seq
            || !key::sha256_hex(&body).starts_with(parsed.hash16)
        {
            continue;
        }
        let mut sizes = BTreeMap::new();
        let mut complete = true;
        for entry in &manifest.entries {
            let found = store.head(&key::blob_key(&store.prefix, &entry.blob))?;
            if found != Some(entry.size) {
                complete = false;
                break;
            }
            sizes.insert(entry.blob.clone(), entry.size);
        }
        if !complete || !is_complete(&manifest, &sizes) {
            continue;
        }
        rows.push(ResumeRow {
            tree: format!("mail/{}", manifest.mailbox),
            key: meta.key,
            seq: manifest.seq,
            parent: manifest.parent,
            kind: manifest.kind,
            jmap_state: manifest.jmap_state,
            written_unix: meta.written_unix,
        });
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::MemoryStore;
    use crate::bucket::Bucket;
    use crate::catalog::{ContactIn, MailboxRole, MailboxRow};
    use crate::commit::MailIn;
    use crate::error::{Error, ErrorKind};
    use crate::key::{self, may_prune};
    use crate::manifest::{Kind, Manifest};
    use crate::policy::Policy;
    use crate::resume::Resume;
    use crate::store::{read_mailbox, CommitStore, ReadStore};
    use crate::test_state::state;

    fn has_bytes(body: &[u8], needle: &[u8]) -> bool {
        body.windows(needle.len()).any(|window| window == needle)
    }

    fn mail(id: &str, body: &[u8]) -> MailIn {
        MailIn {
            jmap_id: id.to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            body: body.to_vec(),
        }
    }

    fn wide_policy() -> Policy {
        Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 100,
            max_pin_secs: 10,
        }
    }

    #[test]
    fn first_commit_is_a_snapshot_and_the_next_is_a_delta() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let ack = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        assert_eq!(ack.kind, Kind::Snapshot);
        assert!(!ack.fork);
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "A");
        assert_eq!(view.entries[0].uid, 1);
        assert!(!view.fork);
        let second = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        assert_eq!(second.kind, Kind::Delta);
        let data = store.load_manifest(&second.data_key).unwrap().unwrap();
        let manifest = Manifest::parse(&data).unwrap();
        assert_eq!(manifest.kind, Kind::Delta);
        assert!(manifest.jmap_state.is_none());
        assert!(!has_bytes(&data, b"jmap_state"));
        let confirm = store.load_manifest(&second.confirm_key).unwrap().unwrap();
        let parsed = Manifest::parse(&confirm).unwrap();
        assert_eq!(parsed.kind, Kind::Confirm);
        assert_eq!(parsed.jmap_state.unwrap().email(), "s2");
        assert!(has_bytes(&confirm, b"jmap_state"));
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s2"),
            other => panic!("expected tokens, got {other:?}"),
        }
        assert!(store
            .object_keys()
            .iter()
            .all(|key| !key.contains("pull.json") && !key.contains("/state/")));
    }

    #[test]
    fn a_second_confirm_with_the_same_parent_is_a_fork() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let ack = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let original = store.get(&ack.confirm_key).unwrap().unwrap();
        let mut confirm = Manifest::parse(&original).unwrap();
        confirm.seq = ack.confirm_seq + 1;
        confirm.jmap_state = Some(state("s3"));
        let body = confirm.canonical().unwrap();
        let key = key::manifest_key("", "acct", "box", confirm.seq, &key::hash16(&body));
        store.plant(&key, &body);
        assert_eq!(store.get(&ack.confirm_key).unwrap().unwrap(), original);
        assert_ne!(key, ack.confirm_key);
        assert_eq!(store.sync_state("acct").unwrap(), Resume::Fork);
        let err = Bucket::put(&store, &ack.confirm_key, b"{}", false).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert!(store
            .object_keys()
            .iter()
            .all(|key| !key.contains("pull.json")));
    }

    #[test]
    fn a_confirm_under_good_with_body_account_evil_is_not_a_token() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let ack = store
            .commit_mailbox("good", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let original = store.get(&ack.confirm_key).unwrap().unwrap();
        let mut confirm = Manifest::parse(&original).unwrap();
        confirm.account = "evil".to_string();
        confirm.seq = ack.confirm_seq + 1;
        confirm.parent = ack.confirm_seq;
        confirm.jmap_state = Some(state("evil"));
        let body = confirm.canonical().unwrap();
        let planted = key::manifest_key("", "good", "box", confirm.seq, &key::hash16(&body));
        store.plant(&planted, &body);
        let view = read_mailbox(&store, "good", "box", None).unwrap();
        assert!(!view.fork);
        match store.sync_state("good").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected the good token, got {other:?}"),
        }
    }

    #[test]
    fn a_confirm_under_other_with_body_mailbox_box_is_not_a_token() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let ack = store
            .commit_mailbox("good", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let original = store.get(&ack.confirm_key).unwrap().unwrap();
        let mut confirm = Manifest::parse(&original).unwrap();
        confirm.mailbox = "box".to_string();
        confirm.seq = ack.confirm_seq + 1;
        confirm.parent = ack.confirm_seq;
        confirm.jmap_state = Some(state("evil"));
        let body = confirm.canonical().unwrap();
        let planted = key::manifest_key("", "good", "other", confirm.seq, &key::hash16(&body));
        assert!(planted.starts_with("manifests/good/other/"));
        store.plant(&planted, &body);
        let view = read_mailbox(&store, "good", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert!(!view.fork);
        let other = read_mailbox(&store, "good", "other", None).unwrap();
        assert_eq!(other.entries.len(), 0);
        assert!(!other.fork);
        match store.sync_state("good").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected the good token, got {other:?}"),
        }
    }

    #[test]
    fn crash_before_confirm_does_not_advance_state() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        store.fail_after(2);
        let err = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        let crashed = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(crashed.entries.len(), 1);
        assert_eq!(crashed.entries[0].jmap_id, "A");
        assert_eq!(store.sync_state("acct").unwrap(), Resume::Empty);
        assert_eq!(store.list_manifests("acct", "box").unwrap().len(), 1);
        let ack = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s9"))
            .unwrap();
        assert!(ack.data_seq > 1);
        assert_eq!(ack.kind, Kind::Snapshot);
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "A");
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s9"),
            other => panic!("expected tokens, got {other:?}"),
        }
    }

    #[test]
    fn two_mailbox_commits_are_not_a_fork() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        store.set_now(1);
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        store.set_now(2);
        let _ = store
            .commit_mailbox("acct", "other", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s2"),
            other => panic!("expected state, got {other:?}"),
        }
    }

    #[test]
    fn a_failed_mail_confirm_after_a_list_commit_is_not_a_fork() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox_list(
                "acct",
                &[MailboxRow {
                    id: "in".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
                }],
                &state("s1"),
            )
            .unwrap();
        store.fail_after(2);
        let err = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s9"))
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        match store.sync_state("acct").unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s1"),
            other => panic!("expected state, got {other:?}"),
        }
    }

    #[test]
    fn a_bad_admin_body_is_an_error() {
        let store = MemoryStore::new("");
        store
            .set_policy(Policy {
                compact_every_commits: 100,
                compact_every_secs: u64::MAX / 4,
                prune_interval_secs: 1,
                retention_secs: 100,
                max_pin_secs: 10,
            })
            .unwrap();
        store.set_now(0);
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        store.plant(&key::admin_prune_key("", "acct", "box"), b"nope");
        let err = store.prune_manifests("acct", "box").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert_eq!(err.detail(), "admin");
        let admin = key::admin_prune_key("", "acct", "box");
        assert_eq!(&store.get(&admin).unwrap().unwrap()[..], b"nope");
        store.set_now(10);
        let ack = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        assert!(store.get(&ack.confirm_key).unwrap().is_some());
        let err = store.prune_manifests("acct", "box").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert_eq!(err.detail(), "admin");
        assert_eq!(&store.get(&admin).unwrap().unwrap()[..], b"nope");
    }

    #[test]
    fn the_contact_tip_follows_the_lowest_key() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let ack = store
            .commit_contacts(
                "acct",
                &[ContactIn {
                    id: "c".to_string(),
                    vcf: b"BEGIN:VCARD".to_vec(),
                    json: b"{}".to_vec(),
                }],
                &state("s1"),
            )
            .unwrap();
        let body = store.get(&ack.confirm_key).unwrap().unwrap();
        let template: serde_json::Value = serde_json::from_slice(&body).unwrap();
        plant_contact(&store, &template, 3, 2);
        plant_contact(&store, &template, 8, 1);
        plant_contact(&store, &template, 9, 8);
        let next = store
            .commit_contacts(
                "acct",
                &[ContactIn {
                    id: "c".to_string(),
                    vcf: b"BEGIN:VCARD".to_vec(),
                    json: b"{}".to_vec(),
                }],
                &state("s2"),
            )
            .unwrap();
        let data = store.get(&next.data_key).unwrap().unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(parsed["parent"], 2);
    }

    fn plant_contact(store: &MemoryStore, template: &serde_json::Value, seq: u64, parent: u64) {
        let mut value = template.clone();
        value["seq"] = serde_json::Value::from(seq);
        value["parent"] = serde_json::Value::from(parent);
        let body = serde_json::to_vec(&value).unwrap();
        let key = key::contact_snapshot_key("", "acct", seq, &key::hash16(&body));
        store.plant(&key, &body);
    }

    #[test]
    fn a_contact_for_account_mailboxes_stays_on_the_contact_tree() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox_list(
                "mailboxes",
                &[MailboxRow {
                    id: "in".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
                }],
                &state("s1"),
            )
            .unwrap();
        let _ = store
            .commit_contacts(
                "mailboxes",
                &[ContactIn {
                    id: "c".to_string(),
                    vcf: b"BEGIN:VCARD".to_vec(),
                    json: b"{}".to_vec(),
                }],
                &state("s2"),
            )
            .unwrap();
        match store.sync_state("mailboxes").unwrap() {
            Resume::Fork => panic!("contact tree joined the mailbox list"),
            Resume::Empty => panic!("expected tokens"),
            Resume::State(_) => {}
        }
    }

    #[test]
    fn a_prefix_with_manifests_still_reads_the_mailbox() {
        let store = MemoryStore::new("root/manifests/extra");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "A");
    }

    #[test]
    fn prune_deletes_an_old_manifest_for_account_blobs() {
        let store = MemoryStore::new("");
        store
            .set_policy(Policy {
                compact_every_commits: 100,
                compact_every_secs: 1,
                prune_interval_secs: u64::MAX / 4,
                retention_secs: 10,
                max_pin_secs: 1,
            })
            .unwrap();
        store.set_now(0);
        let _ = store
            .commit_mailbox("blobs", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        store.set_now(11);
        let ack = store
            .commit_mailbox(
                "blobs",
                "box",
                &[mail("A", b"hello"), mail("B", b"world")],
                &state("s2"),
            )
            .unwrap();
        assert_eq!(ack.kind, Kind::Snapshot);
        let deleted = store.deleted_keys();
        assert!(!deleted.is_empty());
        assert!(deleted.iter().all(|key| may_prune(key)));
        assert!(deleted.iter().any(|key| key.contains("/blobs/")));
        let hash = key::sha256_hex(b"hello");
        assert!(store.get_blob(&hash).unwrap().is_some());
        let blob = key::blob_key("", &hash);
        assert!(Bucket::delete_manifest(&store, &blob).is_err());
    }

    #[test]
    fn a_lost_put_succeeds_only_after_the_same_body_is_read() {
        let store = MemoryStore::new("");
        store.drop_next_put();
        let err = Bucket::put(&store, "k", b"hello", false).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert_eq!(store.resolved_drops(), 0);
        assert_eq!(store.get("k").unwrap().unwrap().as_ref(), b"hello");
        assert_eq!(store.resolved_drops(), 1);

        store.drop_next_put();
        crate::commit::put_new(&store, "m", b"body").unwrap();
        assert_eq!(store.get("m").unwrap().unwrap().as_ref(), b"body");
        assert_eq!(store.resolved_drops(), 2);

        store.fail_after(0);
        let err = crate::commit::put_new(&store, "gone", b"x").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert!(store.get("gone").unwrap().is_none());
        assert_eq!(store.resolved_drops(), 2);
    }

    #[test]
    fn faults_cover_fail_drop_hide_and_reorder() {
        let store = MemoryStore::new("");
        store.fail_after(0);
        assert!(store.put_blob(b"hello").is_err());
        assert!(store.object_keys().is_empty());

        store.drop_next_put();
        let err = store.put_blob(b"hello").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        let hash = key::sha256_hex(b"hello");
        assert_eq!(store.get_blob(&hash).unwrap().unwrap(), b"hello");
        assert_eq!(store.resolved_drops(), 0);

        store.hide_puts(true);
        let hidden = store.put_blob(b"world").unwrap();
        assert!(store.get_blob(&hidden).unwrap().is_none());
        store.flush();
        assert_eq!(store.get_blob(&hidden).unwrap().unwrap(), b"world");

        store.plant("b-higher", b"H");
        store.hide_puts(true);
        store.plant("a-lower", b"L");
        assert_eq!(
            store.reader_keys(),
            vec![
                "b-higher".to_string(),
                key::blob_key("", &hash),
                key::blob_key("", &hidden)
            ]
        );
        store.flush();
        let keys = store.reader_keys();
        let low = keys.iter().position(|key| key == "a-lower").unwrap();
        let high = keys.iter().position(|key| key == "b-higher").unwrap();
        assert!(low < high);
    }

    #[test]
    fn a_same_size_wrong_blob_is_a_conflict() {
        let store = MemoryStore::new("");
        let hash = key::sha256_hex(b"hello");
        let key = key::blob_key("", &hash);
        store.plant(&key, b"XXXXX");
        let err = store.put_blob(b"hello").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert_eq!(err.detail(), "blob body differs");
        assert_eq!(store.get_blob(&hash).unwrap().unwrap(), b"XXXXX");

        let other = key::sha256_hex(b"world");
        store.plant(&key::blob_key("", &other), b"xxxx");
        let err = store.put_blob(b"world").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert_eq!(err.detail(), "blob size differs");
        assert_eq!(store.get_blob(&other).unwrap().unwrap(), b"xxxx");

        let fresh = store.put_blob(b"fresh").unwrap();
        assert_eq!(fresh, key::sha256_hex(b"fresh"));
        assert_eq!(store.get_blob(&fresh).unwrap().unwrap(), b"fresh");
    }

    #[test]
    fn a_lost_blob_put_resolves_when_the_same_body_is_put_again() {
        let store = MemoryStore::new("");
        store.drop_next_put();
        let err = store.put_blob(b"hello").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Io);
        assert_eq!(store.resolved_drops(), 0);
        let hash = key::sha256_hex(b"hello");
        assert_eq!(store.get_blob(&hash).unwrap().unwrap(), b"hello");
        assert_eq!(store.resolved_drops(), 0);
        assert_eq!(store.put_blob(b"hello").unwrap(), hash);
        assert_eq!(store.resolved_drops(), 1);
        assert_eq!(store.get_blob(&hash).unwrap().unwrap(), b"hello");
    }

    #[test]
    fn pointer_loss_and_lock_and_size_do_not_break_the_rules() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        store.fail_pointers(true);
        let ack = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        assert!(store
            .get(&key::pointer_key("", "acct", "box"))
            .unwrap()
            .is_none());
        assert!(store.get(&ack.confirm_key).unwrap().is_some());

        let guard = store.hold("acct").unwrap();
        let err = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LockBusy);
        drop(guard);

        let hash = key::sha256_hex(b"hello");
        store.plant(&key::blob_key("", &hash), b"xxxx");
        let err = store
            .commit_mailbox("other", "box", &[mail("A", b"hello")], &state("s3"))
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        assert_eq!(
            store.get(&key::blob_key("", &hash)).unwrap().unwrap().len(),
            4
        );
    }

    #[test]
    fn prune_never_deletes_a_blob_and_keeps_the_view() {
        let store = MemoryStore::new("");
        store
            .set_policy(Policy {
                compact_every_commits: 100,
                compact_every_secs: 1,
                prune_interval_secs: u64::MAX / 4,
                retention_secs: 10,
                max_pin_secs: 1,
            })
            .unwrap();
        store.set_now(0);
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let hash = key::sha256_hex(b"hello");
        store.set_now(11);
        let ack = store
            .commit_mailbox(
                "acct",
                "box",
                &[mail("A", b"hello"), mail("B", b"world")],
                &state("s2"),
            )
            .unwrap();
        assert_eq!(ack.kind, Kind::Snapshot);
        assert!(store.get_blob(&hash).unwrap().is_some());
        let deleted = store.deleted_keys();
        assert!(!deleted.is_empty());
        assert!(deleted.iter().all(|key| may_prune(key)));
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        let mut ids: Vec<_> = view
            .entries
            .iter()
            .map(|entry| entry.jmap_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["A", "B"]);
        let blob = key::blob_key("", &hash);
        let err = Bucket::delete_manifest(&store, &blob).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert!(store.get_blob(&hash).unwrap().is_some());
    }

    #[test]
    fn a_missing_get_lists_again_and_a_smaller_set_keeps_the_pin() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let first = store.list_manifests("acct", "box").unwrap();
        store.miss_once(&first[0]);
        assert_eq!(
            read_mailbox(&store, "acct", "box", None)
                .unwrap()
                .entries
                .len(),
            1
        );

        let _ = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        let mut pin = BTreeSet::new();
        pin.insert("A".to_string());
        pin.insert("B".to_string());
        for key in store.list_manifests("acct", "box").unwrap() {
            if key::parse_manifest_key(&key).unwrap().seq >= 3 {
                store.hide_key(&key);
            }
        }
        let err = read_mailbox(&store, "acct", "box", Some(&pin)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Shrunk);
        assert!(pin.contains("A") && pin.contains("B"));
    }

    #[test]
    fn a_loaded_omit_is_not_a_pin_error() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox(
                "acct",
                "box",
                &[mail("A", b"hello"), mail("B", b"world")],
                &state("s1"),
            )
            .unwrap();
        plant_kept(&store, &["B"]);
        let mut pin = BTreeSet::new();
        pin.insert("A".to_string());
        let view = read_mailbox(&store, "acct", "box", Some(&pin)).unwrap();
        assert!(view.entries.iter().all(|entry| entry.jmap_id != "A"));
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "B");
        assert!(pin.contains("A"));
        assert_eq!(pin.len(), 1);
    }

    #[test]
    fn an_empty_snapshot_is_not_a_pin_error() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        plant_kept(&store, &[]);
        let mut pin = BTreeSet::new();
        pin.insert("A".to_string());
        let view = read_mailbox(&store, "acct", "box", Some(&pin)).unwrap();
        assert!(view.entries.is_empty());
        assert!(pin.contains("A"));
        assert_eq!(pin.len(), 1);
    }

    fn plant_kept(store: &MemoryStore, keep: &[&str]) {
        let view = read_mailbox(store, "acct", "box", None).unwrap();
        let entries: Vec<_> = view
            .entries
            .iter()
            .filter(|entry| keep.contains(&entry.jmap_id.as_str()))
            .cloned()
            .collect();
        let seq = store
            .list_manifests("acct", "box")
            .unwrap()
            .iter()
            .filter_map(|key| key::parse_manifest_key(key).map(|parsed| parsed.seq))
            .max()
            .unwrap_or(0)
            + 1;
        let snap = Manifest {
            v: 1,
            seq,
            parent: view.seq,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(state("s9")),
            entries: entries.clone(),
        };
        let confirm = Manifest {
            v: 1,
            seq: seq + 1,
            parent: seq,
            kind: Kind::Confirm,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: view.uidvalidity,
            uidnext: view.uidnext,
            jmap_state: Some(state("s9")),
            entries,
        };
        for manifest in [snap, confirm] {
            let body = manifest.canonical().unwrap();
            let key = key::manifest_key("", "acct", "box", manifest.seq, &key::hash16(&body));
            store.plant(&key, &body);
        }
    }

    #[test]
    fn mailbox_list_and_contacts_round_trip() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let rows = [MailboxRow {
            id: "in".to_string(),
            name: "Inbox".to_string(),
            role: Some(MailboxRole::Inbox),
            parent: None,
        }];
        let _ = store
            .commit_mailbox_list("acct", &rows, &state("s1"))
            .unwrap();
        let loaded = store.load_mailbox_list("acct").unwrap();
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.rows[0].role, Some(MailboxRole::Inbox));
        let extra = [
            rows[0].clone(),
            MailboxRow {
                id: "sent".to_string(),
                name: "Sent".to_string(),
                role: None,
                parent: None,
            },
        ];
        let _ = store
            .commit_mailbox_list("acct", &extra, &state("s2"))
            .unwrap();
        assert_eq!(store.load_mailbox_list("acct").unwrap().rows.len(), 2);
        let bad = [MailboxRow {
            id: "x".to_string(),
            name: "a/b".to_string(),
            role: None,
            parent: None,
        }];
        assert!(store
            .commit_mailbox_list("acct", &bad, &state("s3"))
            .is_err());

        let _ = store
            .commit_contacts(
                "acct",
                &[ContactIn {
                    id: "c".to_string(),
                    vcf: b"BEGIN:VCARD".to_vec(),
                    json: b"{}".to_vec(),
                }],
                &state("s4"),
            )
            .unwrap();
        let hash = key::sha256_hex(b"BEGIN:VCARD");
        assert!(store
            .object_keys()
            .iter()
            .any(|key| key == &key::contact_blob_key("", "acct", &hash)));
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s5"))
            .unwrap();
        assert!(store
            .object_keys()
            .iter()
            .any(|key| key == &key::contact_blob_key("", "acct", &hash)));
    }

    #[test]
    fn server_reader_has_no_delete_call() {
        let src = include_str!("store.rs");
        let start = src.find("pub trait ReadStore").expect("read trait");
        let end = src.find("pub trait CommitStore").expect("commit trait");
        let read = &src[start..end];
        assert!(!read.contains("delete"));
        assert!(!read.contains("fn put"));
        assert!(!read.contains("fn commit"));
        assert!(!read.contains("fn prune"));
        accepts_reader(&MemoryStore::new(""));
    }

    fn accepts_reader(_: &dyn ReadStore) {}

    const POINTER_HINT: &[u8] = br#"{"key":"manifests/missing","seq":1,"uidvalidity":1,"v":1}"#;

    struct PointerSwap<'a> {
        store: &'a MemoryStore,
    }

    impl ReadStore for PointerSwap<'_> {
        fn list_manifests(&self, account: &str, mailbox: &str) -> Result<Vec<String>, Error> {
            let keys = self.store.list_manifests(account, mailbox)?;
            self.store
                .plant(&key::pointer_key("", account, mailbox), POINTER_HINT);
            Ok(keys)
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, Error> {
            self.store.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, Error> {
            self.store.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, Error> {
            self.store.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<crate::catalog::MailboxList, Error> {
            self.store.load_mailbox_list(account)
        }
    }

    #[test]
    fn a_pointer_swap_during_a_read_stays_a_hint() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        let pointer = key::pointer_key("", "acct", "box");
        let before = store.get(&pointer).unwrap().unwrap();
        assert_ne!(before.as_ref(), POINTER_HINT);
        let view = read_mailbox(&PointerSwap { store: &store }, "acct", "box", None).unwrap();
        let mut ids: Vec<_> = view
            .entries
            .iter()
            .map(|entry| entry.jmap_id.as_str())
            .collect();
        ids.sort_unstable();
        assert_eq!(ids, ["A", "B"]);
        assert_eq!(store.get(&pointer).unwrap().unwrap().as_ref(), POINTER_HINT);
    }

    #[test]
    fn a_missing_blob_is_not_emitted() {
        let store = MemoryStore::new("");
        store.set_policy(wide_policy()).unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("A", b"hello")], &state("s1"))
            .unwrap();
        let _ = store
            .commit_mailbox("acct", "box", &[mail("B", b"world")], &state("s2"))
            .unwrap();
        let missing = key::sha256_hex(b"world");
        store.hide_key(&key::blob_key("", &missing));
        assert!(store.head_blob(&missing).unwrap().is_none());
        let view = read_mailbox(&store, "acct", "box", None).unwrap();
        assert_eq!(view.entries.len(), 1);
        assert_eq!(view.entries[0].jmap_id, "A");
    }
}
