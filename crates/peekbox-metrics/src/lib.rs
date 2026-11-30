//! Prometheus series for the peekbox IMAP server.
//! This crate records samples and renders Prometheus text.
//! It does not open a socket.
//!
//! Pass an empty `account` before auth.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::sync::atomic::{AtomicBool, Ordering};

use prometheus_client::encoding::prometheus_text::encode;
use prometheus_client::encoding::{EncodeLabelSet, EncodeLabelValue, LabelValueEncoder};
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use prometheus_client::metrics::gauge::Gauge;
use prometheus_client::metrics::histogram::Histogram;
use prometheus_client::registry::{Registry, Unit};

/// Go client latency bounds. The contract does not name bounds.
const LATENCY_BUCKETS: [f64; 11] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

type DurationFamily<S> = Family<S, Histogram, fn() -> Histogram>;

/// Registry of the documented peekbox series.
#[derive(Debug)]
pub struct Metrics {
    registry: Registry,
    connections: Gauge,
    auth: Family<AuthLabels, Counter>,
    command_duration: DurationFamily<CommandLabels>,
    errors: Family<ErrorLabels, Counter>,
    garage_duration: DurationFamily<OpLabels>,
    garage_errors: Family<OpLabels, Counter>,
    cache_hits: Counter,
    cache_requests: Counter,
    manifest_age: Family<MailboxLabels, Gauge>,
    manifest_fork: Family<MailboxLabels, Counter>,
    manifest_count: Family<MailboxLabels, Gauge>,
    manifest_last_prune: Family<MailboxLabels, Gauge>,
    manifest_pruned: Family<MailboxLabels, Counter>,
    rejected_docs: Family<RejectedLabels, Counter>,
    store_up: Gauge,
    auth_ok: AtomicBool,
    list_ok: AtomicBool,
}

impl Metrics {
    /// Build an empty registry.
    /// Unlabeled gauges and counters render at zero.
    /// A labeled family renders after the first sample.
    #[must_use]
    pub fn new() -> Self {
        let mut registry = Registry::default();

        let connections = Gauge::default();
        registry.register(
            "peekbox_connections",
            "Open IMAP sockets",
            connections.clone(),
        );

        let auth = Family::default();
        registry.register("peekbox_auth", "IMAP authentication results", auth.clone());

        let command_duration = Family::new_with_constructor(latency_histogram as fn() -> Histogram);
        registry.register_with_unit(
            "peekbox_command_duration",
            "IMAP command duration",
            Unit::Seconds,
            command_duration.clone(),
        );

        let errors = Family::default();
        registry.register("peekbox_errors", "IMAP session errors", errors.clone());

        let garage_duration = Family::new_with_constructor(latency_histogram as fn() -> Histogram);
        registry.register_with_unit(
            "peekbox_garage_request_duration",
            "Garage request duration",
            Unit::Seconds,
            garage_duration.clone(),
        );

        let garage_errors = Family::default();
        registry.register(
            "peekbox_garage_errors",
            "Garage request errors",
            garage_errors.clone(),
        );

        let cache_hits = Counter::default();
        registry.register(
            "peekbox_cache_hits",
            "Manifest and blob cache hits",
            cache_hits.clone(),
        );

        let cache_requests = Counter::default();
        registry.register(
            "peekbox_cache_requests",
            "Manifest and blob cache requests",
            cache_requests.clone(),
        );

        let manifest_age = Family::default();
        registry.register_with_unit(
            "peekbox_manifest_age",
            "Age of the newest manifest",
            Unit::Seconds,
            manifest_age.clone(),
        );

        let manifest_fork = Family::default();
        registry.register(
            "peekbox_manifest_fork",
            "Mailbox manifest forks",
            manifest_fork.clone(),
        );

        let manifest_count = Family::default();
        registry.register(
            "peekbox_manifest_count",
            "Manifest objects in one mailbox",
            manifest_count.clone(),
        );

        let manifest_last_prune = Family::default();
        registry.register_with_unit(
            "peekbox_manifest_last_prune_timestamp",
            "Unix time of the last prune",
            Unit::Seconds,
            manifest_last_prune.clone(),
        );

        let manifest_pruned = Family::default();
        registry.register(
            "peekbox_manifest_pruned",
            "Manifest objects removed by prune",
            manifest_pruned.clone(),
        );

        let rejected_docs = Family::default();
        registry.register(
            "peekbox_store_rejected_docs",
            "Listed documents that failed to parse",
            rejected_docs.clone(),
        );

        let store_up = Gauge::default();
        registry.register(
            "peekbox_store_up",
            "1 after IMAP auth and one mailbox list",
            store_up.clone(),
        );

        Self {
            registry,
            connections,
            auth,
            command_duration,
            errors,
            garage_duration,
            garage_errors,
            cache_hits,
            cache_requests,
            manifest_age,
            manifest_fork,
            manifest_count,
            manifest_last_prune,
            manifest_pruned,
            rejected_docs,
            store_up,
            auth_ok: AtomicBool::new(false),
            list_ok: AtomicBool::new(false),
        }
    }

    /// Record one successful IMAP authentication.
    /// The gauge stays 0 until one mailbox list also loads.
    pub fn note_auth_ok(&self) {
        self.auth_ok.store(true, Ordering::Release);
        self.publish_store_up();
    }

    /// Record one successful mailbox-list load.
    /// The gauge stays 0 until IMAP authentication also succeeds.
    pub fn note_mailbox_list(&self) {
        self.list_ok.store(true, Ordering::Release);
        self.publish_store_up();
    }

    /// `peekbox_store_up`.
    /// `1` after auth and one mailbox list. It does not return to `0`.
    #[must_use]
    pub fn store_up(&self) -> i64 {
        self.store_up.get()
    }

    fn publish_store_up(&self) {
        if self.auth_ok.load(Ordering::Acquire) && self.list_ok.load(Ordering::Acquire) {
            self.store_up.set(1);
        }
    }

    /// Add one open socket.
    pub fn inc_connections(&self) {
        self.connections.inc();
    }

    /// Remove one open socket.
    pub fn dec_connections(&self) {
        self.connections.dec();
    }

    /// Record one authentication result.
    /// `account` is empty before auth.
    pub fn record_auth(&self, mechanism: &str, result: &str, account: &str) {
        self.auth
            .get_or_create(&AuthLabels {
                mechanism: mechanism.to_owned(),
                result: result.to_owned(),
                account: account.to_owned(),
            })
            .inc();
    }

    /// Record one command duration in seconds.
    /// `account` is empty before auth.
    pub fn observe_command(&self, command: &str, account: &str, seconds: f64) {
        self.command_duration
            .get_or_create(&CommandLabels {
                command: command.to_owned(),
                account: account.to_owned(),
            })
            .observe(seconds);
    }

    /// Record one session error.
    /// `account` is empty before auth.
    pub fn record_error(&self, kind: ErrorKind, account: &str) {
        self.errors
            .get_or_create(&ErrorLabels {
                r#type: kind,
                account: account.to_owned(),
            })
            .inc();
    }

    /// Record one Garage request duration in seconds.
    pub fn observe_garage(&self, op: &str, seconds: f64) {
        self.garage_duration
            .get_or_create(&OpLabels { op: op.to_owned() })
            .observe(seconds);
    }

    /// Record one Garage request error.
    pub fn record_garage_error(&self, op: &str) {
        self.garage_errors
            .get_or_create(&OpLabels { op: op.to_owned() })
            .inc();
    }

    /// Record one cache hit.
    pub fn inc_cache_hits(&self) {
        self.cache_hits.inc();
    }

    /// Record one cache request.
    pub fn inc_cache_requests(&self) {
        self.cache_requests.inc();
    }

    /// Set the age of the newest manifest, in seconds.
    pub fn set_manifest_age(&self, account: &str, mailbox: &str, seconds: i64) {
        self.manifest_age
            .get_or_create(&mailbox_labels(account, mailbox))
            .set(seconds);
    }

    /// Record one manifest fork.
    pub fn inc_manifest_fork(&self, account: &str, mailbox: &str) {
        self.manifest_fork
            .get_or_create(&mailbox_labels(account, mailbox))
            .inc();
    }

    /// Set the manifest object count for one mailbox.
    pub fn set_manifest_count(&self, account: &str, mailbox: &str, count: i64) {
        self.manifest_count
            .get_or_create(&mailbox_labels(account, mailbox))
            .set(count);
    }

    /// Set the Unix time of the last prune, in seconds.
    pub fn set_manifest_last_prune(&self, account: &str, mailbox: &str, unix_seconds: i64) {
        self.manifest_last_prune
            .get_or_create(&mailbox_labels(account, mailbox))
            .set(unix_seconds);
    }

    /// Add one rejected listed document.
    /// `kind` is `list`. `reason` is a short label, not the body.
    pub fn inc_rejected_doc(&self, kind: &str, reason: &str) {
        self.rejected_docs
            .get_or_create(&RejectedLabels {
                kind: kind.to_owned(),
                reason: reason.to_owned(),
            })
            .inc();
    }

    /// Add `count` to the pruned manifest total.
    pub fn inc_manifest_pruned(&self, account: &str, mailbox: &str, count: u64) {
        self.manifest_pruned
            .get_or_create(&mailbox_labels(account, mailbox))
            .inc_by(count);
    }

    /// Render the Prometheus text exposition.
    ///
    /// # Panics
    ///
    /// Panics when the encoder returns an error. A `String` writer does not fail.
    #[must_use]
    pub fn render(&self) -> String {
        let mut text = String::new();
        encode(&mut text, &self.registry).expect("string encode");
        text
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

/// The `type` label on `peekbox_errors_total`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ErrorKind {
    /// The value `parse`.
    Parse,
    /// The value `auth`.
    Auth,
    /// The value `store`.
    Store,
    /// The value `tls`.
    Tls,
    /// The value `protocol`.
    Protocol,
}

impl ErrorKind {
    /// Return the label value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Parse => "parse",
            Self::Auth => "auth",
            Self::Store => "store",
            Self::Tls => "tls",
            Self::Protocol => "protocol",
        }
    }
}

impl EncodeLabelValue for ErrorKind {
    fn encode(&self, encoder: &mut LabelValueEncoder) -> Result<(), std::fmt::Error> {
        std::fmt::Write::write_str(encoder, self.as_str())
    }
}

fn latency_histogram() -> Histogram {
    Histogram::new(LATENCY_BUCKETS)
}

fn mailbox_labels(account: &str, mailbox: &str) -> MailboxLabels {
    MailboxLabels {
        account: account.to_owned(),
        mailbox: mailbox.to_owned(),
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct AuthLabels {
    mechanism: String,
    result: String,
    account: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct CommandLabels {
    command: String,
    account: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct ErrorLabels {
    r#type: ErrorKind,
    account: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct OpLabels {
    op: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct MailboxLabels {
    account: String,
    mailbox: String,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq, EncodeLabelSet)]
struct RejectedLabels {
    kind: String,
    reason: String,
}

#[cfg(test)]
mod tests {
    use super::{ErrorKind, Metrics};

    const NAMES: &[&str] = &[
        "peekbox_connections",
        "peekbox_auth_total",
        "peekbox_command_duration_seconds",
        "peekbox_errors_total",
        "peekbox_garage_request_duration_seconds",
        "peekbox_garage_errors_total",
        "peekbox_cache_hits_total",
        "peekbox_cache_requests_total",
        "peekbox_manifest_age_seconds",
        "peekbox_manifest_fork_total",
        "peekbox_manifest_count",
        "peekbox_manifest_last_prune_timestamp_seconds",
        "peekbox_manifest_pruned_total",
        "peekbox_store_rejected_docs_total",
        "peekbox_store_up",
    ];

    const HISTOGRAMS: &[&str] = &[
        "peekbox_command_duration_seconds",
        "peekbox_garage_request_duration_seconds",
    ];

    #[test]
    fn render_lists_each_documented_name() {
        fn assert_sync<T: Sync>() {}
        assert_sync::<Metrics>();

        let metrics = Metrics::new();
        let fresh = metrics.render();
        assert!(
            fresh.contains("peekbox_connections 0\n"),
            "missing zero gauge:\n{fresh}"
        );
        assert!(
            !fresh.contains("peekbox_auth_total"),
            "empty family must stay out of the text:\n{fresh}"
        );

        metrics.inc_connections();
        metrics.record_auth("PLAIN", "ok", "");
        metrics.observe_command("SELECT", "", 0.01);
        for kind in [
            ErrorKind::Parse,
            ErrorKind::Auth,
            ErrorKind::Store,
            ErrorKind::Tls,
            ErrorKind::Protocol,
        ] {
            metrics.record_error(kind, "");
        }
        metrics.observe_garage("GET", 0.02);
        metrics.record_garage_error("GET");
        metrics.inc_cache_hits();
        metrics.inc_cache_requests();
        metrics.set_manifest_age("ada", "INBOX", 3);
        metrics.inc_manifest_fork("ada", "INBOX");
        metrics.set_manifest_count("ada", "INBOX", 4);
        metrics.set_manifest_last_prune("ada", "INBOX", 1_700_000_000);
        metrics.inc_manifest_pruned("ada", "INBOX", 2);
        metrics.inc_rejected_doc("list", "uidnext");

        let text = metrics.render();
        for name in NAMES {
            assert!(text.contains(name), "missing {name}\n{text}");
        }

        for name in sample_names(&text) {
            assert!(allowed_sample(name), "undocumented series {name}\n{text}");
        }

        assert!(
            text.contains("peekbox_auth_total{mechanism=\"PLAIN\",result=\"ok\",account=\"\"} 1\n")
        );
        assert!(text.contains("peekbox_errors_total{type=\"parse\",account=\"\"} 1\n"));
        assert!(text.contains("peekbox_errors_total{type=\"auth\",account=\"\"} 1\n"));
        assert!(text.contains("peekbox_errors_total{type=\"store\",account=\"\"} 1\n"));
        assert!(text.contains("peekbox_errors_total{type=\"tls\",account=\"\"} 1\n"));
        assert!(text.contains("peekbox_errors_total{type=\"protocol\",account=\"\"} 1\n"));
        assert!(text.contains("peekbox_connections 1\n"));
        assert!(text.contains("peekbox_cache_hits_total 1\n"));
        assert!(text.contains("peekbox_cache_requests_total 1\n"));
        assert!(text.contains("peekbox_garage_errors_total{op=\"GET\"} 1\n"));
        assert!(
            text.contains("peekbox_manifest_age_seconds{account=\"ada\",mailbox=\"INBOX\"} 3\n")
        );
        assert!(text.contains("peekbox_manifest_fork_total{account=\"ada\",mailbox=\"INBOX\"} 1\n"));
        assert!(text.contains("peekbox_manifest_count{account=\"ada\",mailbox=\"INBOX\"} 4\n"));
        assert!(text.contains(
            "peekbox_manifest_last_prune_timestamp_seconds{account=\"ada\",mailbox=\"INBOX\"} 1700000000\n"
        ));
        assert!(
            text.contains("peekbox_manifest_pruned_total{account=\"ada\",mailbox=\"INBOX\"} 2\n")
        );
        assert!(text
            .contains("peekbox_store_rejected_docs_total{kind=\"list\",reason=\"uidnext\"} 1\n"));
        assert!(text
            .contains("peekbox_command_duration_seconds_bucket{command=\"SELECT\",account=\"\""));
        assert!(text.contains("peekbox_garage_request_duration_seconds_sum{op=\"GET\"}"));

        metrics.dec_connections();
        assert!(metrics.render().contains("peekbox_connections 0\n"));
    }

    fn sample_names(text: &str) -> Vec<&str> {
        text.lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let head = line.split('{').next().unwrap_or(line);
                head.split_whitespace().next().unwrap_or(head)
            })
            .collect()
    }

    fn allowed_sample(name: &str) -> bool {
        if NAMES.contains(&name) {
            return true;
        }
        HISTOGRAMS.iter().any(|base| {
            name.strip_prefix(base)
                .is_some_and(|rest| matches!(rest, "_bucket" | "_sum" | "_count"))
        })
    }

    #[test]
    fn store_up_is_zero_until_auth_and_one_list() {
        let metrics = Metrics::new();
        let fresh = metrics.render();
        assert!(fresh.contains("# TYPE peekbox_store_up gauge\n"), "{fresh}");
        assert!(fresh.contains("peekbox_store_up 0\n"), "{fresh}");
        assert!(!fresh.contains("peekbox_store_up{"), "{fresh}");
        assert_eq!(metrics.store_up(), 0);

        metrics.note_auth_ok();
        assert_eq!(metrics.store_up(), 0, "auth without a list");

        let listed = Metrics::new();
        listed.note_mailbox_list();
        assert_eq!(listed.store_up(), 0, "a list without auth");

        metrics.note_mailbox_list();
        assert_eq!(metrics.store_up(), 1);
        assert!(metrics.render().contains("peekbox_store_up 1\n"));

        listed.note_auth_ok();
        assert_eq!(listed.store_up(), 1);
        listed.note_auth_ok();
        listed.note_mailbox_list();
        assert_eq!(listed.store_up(), 1, "the gauge stays 1");
    }
}
