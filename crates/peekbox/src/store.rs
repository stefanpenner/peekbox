//! One shared reader. The server clones the handle per socket.
//! The cache is outside `Metered`. A hit records no Garage sample.
//! `Metered` records one sample for each call that reaches it.
//! A list records the manifest count, the manifest age, and the prune total.
//! A successful mailbox list records one load for `peekbox_store_up`.
//! A mailbox read records one fork when the view has a fork.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use peekbox_metrics::Metrics;
use peekbox_store::{Cached, ListedManifest, MailboxList, ReadStore};
use serde::Deserialize;

/// `Arc` around a [`ReadStore`]. Each session clones the handle.
/// The handle keeps the mailbox read cache.
#[must_use]
pub struct SharedStore<S> {
    inner: Arc<Cached<S>>,
}

impl<S> Clone for SharedStore<S> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<S> SharedStore<S> {
    /// Share `store` with every socket. `poll` is the list window.
    pub fn new(store: S, poll: Duration) -> Self {
        Self {
            inner: Arc::new(Cached::process(store, poll)),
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

    fn list_manifest_meta(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<ListedManifest>, peekbox_store::Error> {
        self.inner.list_manifest_meta(account, mailbox)
    }

    fn note_fork(&self, account: &str, mailbox: &str, fork: bool) {
        self.inner.note_fork(account, mailbox, fork);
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
    seen_pruned: Arc<Mutex<BTreeMap<(String, String), u64>>>,
}

#[derive(Deserialize)]
struct AdminPrune {
    last_prune_unix: u64,
    #[serde(default)]
    pruned_total: u64,
}

impl<S> Metered<S> {
    pub(crate) fn new(inner: S, metrics: Arc<Metrics>) -> Self {
        Self {
            inner,
            metrics,
            seen_pruned: Arc::new(Mutex::new(BTreeMap::new())),
        }
    }
}

/// The live stack. The cache is outside the meter.
pub(crate) fn metered_store<S>(
    store: S,
    metrics: Arc<Metrics>,
    poll: Duration,
) -> SharedStore<Metered<S>> {
    SharedStore::new(Metered::new(store, metrics), poll)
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

    /// LIST has the count and the object time. The admin object has the prune record.
    fn note_mailbox(&self, account: &str, mailbox: &str, rows: &[ListedManifest]) {
        self.note_count(account, mailbox, rows.len());
        self.note_age(account, mailbox, rows);
        self.note_admin(account, mailbox, rows);
    }

    fn note_count(&self, account: &str, mailbox: &str, count: usize) {
        let Ok(count) = i64::try_from(count) else {
            return;
        };
        self.metrics.set_manifest_count(account, mailbox, count);
    }

    fn note_age(&self, account: &str, mailbox: &str, rows: &[ListedManifest]) {
        let Some(written) = rows.iter().filter_map(|row| row.written_unix).max() else {
            return;
        };
        let age = unix_now().saturating_sub(written);
        let Ok(seconds) = i64::try_from(age) else {
            return;
        };
        self.metrics.set_manifest_age(account, mailbox, seconds);
    }

    fn note_admin(&self, account: &str, mailbox: &str, rows: &[ListedManifest]) {
        let Some(prefix) = prefix_of(rows, account, mailbox) else {
            return;
        };
        let key = peekbox_store::key::admin_prune_key(&prefix, account, mailbox);
        let Ok(Some(bytes)) = self.call("GET", || self.inner.load_manifest(&key)) else {
            return;
        };
        let Ok(admin) = serde_json::from_slice::<AdminPrune>(&bytes) else {
            return;
        };
        self.note_pruned(account, mailbox, admin.pruned_total);
        let Ok(unix) = i64::try_from(admin.last_prune_unix) else {
            return;
        };
        self.metrics.set_manifest_last_prune(account, mailbox, unix);
    }

    /// Count and log each listed document that failed to parse.
    /// The warning has the key. It does not have the body.
    fn note_rejected(&self, list: &MailboxList) {
        for doc in &list.rejected {
            self.metrics.inc_rejected_doc(&doc.kind, &doc.reason);
            let key = doc.key.as_str();
            tracing::warn!(%key, "rejected doc");
        }
    }

    /// Add only the increase. A smaller total adds nothing.
    fn note_pruned(&self, account: &str, mailbox: &str, total: u64) {
        let id = (account.to_owned(), mailbox.to_owned());
        let mut seen = self
            .seen_pruned
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let last = seen.get(&id).copied().unwrap_or(0);
        if total <= last {
            return;
        }
        self.metrics
            .inc_manifest_pruned(account, mailbox, total - last);
        seen.insert(id, total);
    }
}

impl<S: ReadStore> ReadStore for Metered<S> {
    fn list_manifests(
        &self,
        account: &str,
        mailbox: &str,
    ) -> Result<Vec<String>, peekbox_store::Error> {
        let rows = self.call("LIST", || self.inner.list_manifest_meta(account, mailbox))?;
        self.note_mailbox(account, mailbox, &rows);
        Ok(rows.into_iter().map(|row| row.key).collect())
    }

    fn note_fork(&self, account: &str, mailbox: &str, fork: bool) {
        if fork {
            self.metrics.inc_manifest_fork(account, mailbox);
        }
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
        let list = self.call("GET", || self.inner.load_mailbox_list(account))?;
        self.note_rejected(&list);
        self.metrics.note_mailbox_list();
        Ok(list)
    }
}

fn prefix_of(rows: &[ListedManifest], account: &str, mailbox: &str) -> Option<String> {
    let mut marker = peekbox_store::key::manifest_prefix("", account, mailbox);
    marker.push('/');
    rows.iter().find_map(|row| {
        let at = row.key.find(&marker)?;
        Some(row.key[..at].trim_end_matches('/').to_owned())
    })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use peekbox_metrics::Metrics;
    use peekbox_store::key::{self, hash16};
    use peekbox_store::{
        read_mailbox, CommitStore, JmapState, Kind, MailIn, MailboxList, Manifest, MemoryStore,
        ReadStore,
    };

    use super::{metered_store, Metered, SharedStore};

    fn state(email: &str) -> JmapState {
        JmapState::new(email, "m1", "c1", "a1").expect("state")
    }

    fn mail(id: &str, body: &[u8]) -> MailIn {
        MailIn {
            jmap_id: id.to_string(),
            flags: vec!["\\Seen".to_string()],
            internaldate: "2026-11-27T00:00:00Z".to_string(),
            body: body.to_vec(),
        }
    }

    fn committed() -> MemoryStore {
        let store = MemoryStore::new("");
        let _ = store
            .commit_mailbox("ada", "inbox", &[mail("A", b"hello")], &state("s1"))
            .expect("commit");
        store
    }

    fn wrap(store: MemoryStore) -> (Metered<SharedStore<MemoryStore>>, Arc<Metrics>) {
        let metrics = Arc::new(Metrics::new());
        let metered = Metered::new(
            SharedStore::new(store, std::time::Duration::from_secs(30)),
            Arc::clone(&metrics),
        );
        (metered, metrics)
    }

    fn series_value(text: &str, name: &str) -> u64 {
        let line = text
            .lines()
            .find(|line| line.starts_with(name) && line.contains('{'))
            .unwrap_or_else(|| panic!("missing {name}\n{text}"));
        let value = line
            .rsplit(' ')
            .next()
            .unwrap_or_else(|| panic!("value {line}"));
        value.parse().unwrap_or_else(|_| panic!("number {value}"))
    }

    fn garage_count(text: &str, op: &str) -> u64 {
        let name = format!("peekbox_garage_request_duration_seconds_count{{op=\"{op}\"}}");
        series_value(text, &name)
    }

    fn plant(store: &MemoryStore, manifest: &Manifest) {
        let body = manifest.canonical().expect("canonical");
        let key = key::manifest_key("", "ada", "inbox", manifest.seq, &hash16(&body));
        store.plant(&key, &body);
    }

    fn plant_admin(store: &MemoryStore, total: u64) {
        let key = key::admin_prune_key("", "ada", "inbox");
        let body = format!(r#"{{"last_prune_unix":10,"pruned_total":{total},"v":1}}"#);
        store.plant(&key, body.as_bytes());
    }

    #[test]
    fn one_fork_read_adds_one_to_the_fork_total() {
        let store = committed();
        let ack = store
            .commit_mailbox("ada", "inbox", &[mail("B", b"world")], &state("s2"))
            .expect("second");
        let snap = Manifest {
            v: 1,
            seq: ack.confirm_seq + 1,
            parent: 0,
            kind: Kind::Snapshot,
            account: "ada".to_string(),
            mailbox: "inbox".to_string(),
            uidvalidity: 1,
            uidnext: 3,
            jmap_state: Some(state("s3")),
            entries: Vec::new(),
        };
        let confirm = Manifest {
            seq: snap.seq + 1,
            parent: snap.seq,
            kind: Kind::Confirm,
            jmap_state: Some(state("s4")),
            ..snap.clone()
        };
        plant(&store, &snap);
        plant(&store, &confirm);
        let metrics = Arc::new(Metrics::new());
        let shared = metered_store(
            store,
            Arc::clone(&metrics),
            std::time::Duration::from_secs(30),
        );
        let view = read_mailbox(&shared, "ada", "inbox", None).expect("read");
        assert!(view.fork, "the read must observe a fork");
        assert_eq!(
            series_value(&metrics.render(), "peekbox_manifest_fork_total"),
            1
        );
        let again = read_mailbox(&shared, "ada", "inbox", None).expect("again");
        assert!(again.fork);
        assert_eq!(
            series_value(&metrics.render(), "peekbox_manifest_fork_total"),
            2
        );
    }

    #[test]
    fn a_prune_total_read_twice_stays_at_that_total() {
        let store = committed();
        plant_admin(&store, 4);
        let (metered, metrics) = wrap(store.clone());
        let _ = read_mailbox(&metered, "ada", "inbox", None).expect("first");
        assert_eq!(
            series_value(&metrics.render(), "peekbox_manifest_pruned_total"),
            4
        );
        let _ = read_mailbox(&metered, "ada", "inbox", None).expect("second");
        let text = metrics.render();
        assert_eq!(series_value(&text, "peekbox_manifest_pruned_total"), 4);
        assert!(text.contains(
            "peekbox_manifest_last_prune_timestamp_seconds{account=\"ada\",mailbox=\"inbox\"} 10\n"
        ));
        plant_admin(&store, 3);
        let _ = read_mailbox(&metered, "ada", "inbox", None).expect("smaller");
        assert_eq!(
            series_value(&metrics.render(), "peekbox_manifest_pruned_total"),
            4
        );
        plant_admin(&store, 6);
        let _ = read_mailbox(&metered, "ada", "inbox", None).expect("increase");
        assert_eq!(
            series_value(&metrics.render(), "peekbox_manifest_pruned_total"),
            6
        );
    }

    #[test]
    fn one_manifest_written_time_sets_the_manifest_age() {
        let written = 1_700_000_000;
        let store = MemoryStore::new("");
        store.set_now(written);
        let _ = store
            .commit_mailbox("ada", "inbox", &[mail("A", b"hello")], &state("s1"))
            .expect("commit");
        let (metered, metrics) = wrap(store);
        let before = super::unix_now();
        let _ = read_mailbox(&metered, "ada", "inbox", None).expect("read");
        let after = super::unix_now();
        let age = series_value(&metrics.render(), "peekbox_manifest_age_seconds");
        assert!(
            age >= before.saturating_sub(written),
            "{age} before {before}"
        );
        assert!(age <= after.saturating_sub(written), "{age} after {after}");
    }

    #[test]
    fn a_rejected_list_doc_adds_one_and_logs_the_key() {
        let store = MemoryStore::new("");
        let row = peekbox_store::MailboxRow {
            id: "arc".to_string(),
            name: "Archive".to_string(),
            role: Some(peekbox_store::MailboxRole::Archive),
            parent: None,
        };
        let _ack = store
            .commit_mailbox_list("ada", &[row], &state("s1"))
            .expect("list");
        let bad = br#"{"secret":"SECRET-BODY","uidnext":1}"#;
        let bad_key = key::mailbox_snapshot_key("", "ada", 9, "0123456789abcdef");
        store.plant(&bad_key, bad);
        let (metered, metrics) = wrap(store);
        let buf = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let capture = Arc::clone(&buf);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .without_time()
            .with_writer(move || LogBuf(Arc::clone(&capture)))
            .finish();
        let loaded = tracing::subscriber::with_default(subscriber, || {
            metered.load_mailbox_list("ada").expect("list")
        });
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(
            loaded.rows[0].role,
            Some(peekbox_store::MailboxRole::Archive)
        );
        assert_eq!(
            series_value(&metrics.render(), "peekbox_store_rejected_docs_total"),
            1
        );
        let text = String::from_utf8(buf.lock().expect("log").clone()).expect("utf8");
        assert!(text.contains(&bad_key), "{text}");
        assert!(text.contains("rejected doc"), "{text}");
        assert!(!text.contains("SECRET-BODY"), "{text}");
    }

    #[test]
    fn a_rejected_contact_adds_one_and_logs_the_key() {
        let store = MemoryStore::new("");
        let bad = br#"{"secret":"SECRET-BODY","uidvalidity":1}"#;
        let bad_key = key::contact_snapshot_key("", "ada", 1, "0123456789abcdef");
        store.plant(&bad_key, bad);
        let (metered, metrics) = wrap(store);
        let buf = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let capture = Arc::clone(&buf);
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::WARN)
            .without_time()
            .with_writer(move || LogBuf(Arc::clone(&capture)))
            .finish();
        tracing::subscriber::with_default(subscriber, || {
            let _loaded = metered.load_mailbox_list("ada").expect("list");
        });
        let text = metrics.render();
        assert!(
            text.contains(
                "peekbox_store_rejected_docs_total{kind=\"contact\",reason=\"uidvalidity\"} 1\n"
            ),
            "{text}"
        );
        let log = String::from_utf8(buf.lock().expect("log").clone()).expect("utf8");
        assert!(log.contains(&bad_key), "{log}");
        assert!(log.contains("rejected doc"), "{log}");
        assert!(!log.contains("SECRET-BODY"), "{log}");
    }

    struct LogBuf(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for LogBuf {
        fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log").extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    struct NoTime;

    impl ReadStore for NoTime {
        fn list_manifests(
            &self,
            _account: &str,
            _mailbox: &str,
        ) -> Result<Vec<String>, peekbox_store::Error> {
            Ok(vec!["manifests/ada/inbox/one.json".to_string()])
        }

        fn load_manifest(&self, _key: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            Ok(None)
        }

        fn head_blob(&self, _hash: &str) -> Result<Option<u64>, peekbox_store::Error> {
            Ok(None)
        }

        fn get_blob(&self, _hash: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            Ok(None)
        }

        fn load_mailbox_list(&self, _account: &str) -> Result<MailboxList, peekbox_store::Error> {
            Err(peekbox_store::Error::io("unused"))
        }
    }

    #[test]
    fn a_missing_written_time_leaves_the_age_unset() {
        let metrics = Arc::new(Metrics::new());
        let metered = Metered::new(NoTime, Arc::clone(&metrics));
        metered.list_manifests("ada", "inbox").expect("list");
        let text = metrics.render();
        assert!(!text.contains("peekbox_manifest_age_seconds{"), "{text}");
    }

    #[derive(Clone)]
    struct Counting {
        inner: MemoryStore,
        lists: Arc<AtomicUsize>,
        gets: Arc<Mutex<Vec<String>>>,
        heads: Arc<AtomicUsize>,
    }

    impl Counting {
        fn new(inner: MemoryStore) -> Self {
            Self {
                inner,
                lists: Arc::new(AtomicUsize::new(0)),
                gets: Arc::new(Mutex::new(Vec::new())),
                heads: Arc::new(AtomicUsize::new(0)),
            }
        }

        fn lists(&self) -> usize {
            self.lists.load(Ordering::Relaxed)
        }

        fn heads(&self) -> usize {
            self.heads.load(Ordering::Relaxed)
        }

        fn manifest_gets(&self) -> usize {
            self.gets
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .filter(|key| peekbox_store::key::parse_manifest_key(key).is_some())
                .count()
        }
    }

    impl ReadStore for Counting {
        fn list_manifests(
            &self,
            account: &str,
            mailbox: &str,
        ) -> Result<Vec<String>, peekbox_store::Error> {
            self.lists.fetch_add(1, Ordering::Relaxed);
            self.inner.list_manifests(account, mailbox)
        }

        fn load_manifest(&self, key: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            self.gets
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(key.to_string());
            self.inner.load_manifest(key)
        }

        fn head_blob(&self, hash: &str) -> Result<Option<u64>, peekbox_store::Error> {
            self.heads.fetch_add(1, Ordering::Relaxed);
            self.inner.head_blob(hash)
        }

        fn get_blob(&self, hash: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            self.inner.get_blob(hash)
        }

        fn load_mailbox_list(&self, account: &str) -> Result<MailboxList, peekbox_store::Error> {
            self.inner.load_mailbox_list(account)
        }
    }

    #[test]
    fn a_shared_store_keeps_the_cache_across_reads() {
        let counts = Counting::new(committed());
        let shared = SharedStore::new(counts.clone(), std::time::Duration::from_secs(30));
        let view = read_mailbox(&shared, "ada", "inbox", None).expect("read");
        assert_eq!(view.entries.len(), 1);
        let lists = counts.lists();
        let gets = counts.manifest_gets();
        let heads = counts.heads();
        assert!(lists >= 1 && gets >= 1 && heads >= 1);

        let again = shared.clone();
        let second = read_mailbox(&again, "ada", "inbox", None).expect("again");
        assert_eq!(second, view);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.manifest_gets(), gets);
        assert_eq!(counts.heads(), heads);

        let metered = Metered::new(shared, Arc::new(Metrics::new()));
        let third = read_mailbox(&metered, "ada", "inbox", None).expect("metered");
        assert_eq!(third, view);
        assert_eq!(third.entries[0].uid, view.entries[0].uid);
        assert_eq!(counts.lists(), lists);
        assert_eq!(counts.manifest_gets(), gets);
        assert_eq!(counts.heads(), heads);
    }

    #[test]
    fn a_second_read_does_not_grow_the_head_metric() {
        let metrics = Arc::new(Metrics::new());
        let store = metered_store(
            committed(),
            Arc::clone(&metrics),
            std::time::Duration::from_secs(30),
        );
        let view = read_mailbox(&store, "ada", "inbox", None).expect("read");
        let text = metrics.render();
        let heads = garage_count(&text, "HEAD");
        let gets = garage_count(&text, "GET");
        let lists = garage_count(&text, "LIST");
        assert_eq!(heads, u64::try_from(view.entries.len()).expect("len"));
        assert!(gets >= 1, "{text}");
        assert!(lists >= 1, "{text}");
        let again = store.clone();
        let second = read_mailbox(&again, "ada", "inbox", None).expect("again");
        assert_eq!(second, view);
        let warm = metrics.render();
        assert_eq!(garage_count(&warm, "HEAD"), heads, "{warm}");
        assert_eq!(garage_count(&warm, "GET"), gets, "{warm}");
        assert_eq!(garage_count(&warm, "LIST"), lists, "{warm}");
    }

    #[test]
    fn a_list_without_auth_leaves_store_up_at_zero() {
        let (metered, metrics) = wrap(MemoryStore::new(""));
        metered.load_mailbox_list("ada").expect("list");
        assert_eq!(metrics.store_up(), 0);
        metrics.note_auth_ok();
        assert_eq!(metrics.store_up(), 1);
    }

    #[test]
    fn a_failed_list_does_not_raise_store_up() {
        let metrics = Arc::new(Metrics::new());
        metrics.note_auth_ok();
        let metered = Metered::new(NoTime, Arc::clone(&metrics));
        assert!(metered.load_mailbox_list("ada").is_err());
        assert_eq!(metrics.store_up(), 0);
    }

    struct OnceThenFail {
        hits: AtomicUsize,
    }

    impl ReadStore for OnceThenFail {
        fn list_manifests(
            &self,
            _account: &str,
            _mailbox: &str,
        ) -> Result<Vec<String>, peekbox_store::Error> {
            Ok(Vec::new())
        }

        fn load_manifest(&self, _key: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            Ok(None)
        }

        fn head_blob(&self, _hash: &str) -> Result<Option<u64>, peekbox_store::Error> {
            Ok(None)
        }

        fn get_blob(&self, _hash: &str) -> Result<Option<Vec<u8>>, peekbox_store::Error> {
            Ok(None)
        }

        fn load_mailbox_list(&self, _account: &str) -> Result<MailboxList, peekbox_store::Error> {
            if self.hits.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(MailboxList {
                    seq: 0,
                    fork: false,
                    rows: Vec::new(),
                    rejected: Vec::new(),
                })
            } else {
                Err(peekbox_store::Error::io("later"))
            }
        }
    }

    #[test]
    fn a_later_list_error_keeps_store_up_at_one() {
        let metrics = Arc::new(Metrics::new());
        metrics.note_auth_ok();
        let metered = Metered::new(
            OnceThenFail {
                hits: AtomicUsize::new(0),
            },
            Arc::clone(&metrics),
        );
        metered.load_mailbox_list("ada").expect("first");
        assert_eq!(metrics.store_up(), 1);
        assert!(metered.load_mailbox_list("ada").is_err());
        assert_eq!(metrics.store_up(), 1);
        assert!(metrics.render().contains("peekbox_store_up 1\n"));
    }
}
