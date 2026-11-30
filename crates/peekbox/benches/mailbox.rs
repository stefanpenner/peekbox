//! 50 000 messages in one memory mailbox.
//! `cargo bench` ignores this test.
//! Repeat with `cargo test --release --config 'profile.release.strip="none"' --manifest-path crates/peekbox/Cargo.toml --bench mailbox -- --nocapture`.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Instant;

use peekbox_imap::Session;
use peekbox_store::{CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore, Policy};

const MESSAGES: usize = 50_000;
const WARMUP: usize = 5;
const SAMPLES: usize = 100;
const DATE: &str = "2026-11-27T00:00:00Z";

const SELECT: &[u8] = b"a SELECT INBOX\r\n";
const FETCH: &[u8] = b"f FETCH 1 (BODY.PEEK[])\r\n";
const SEARCH: &[u8] = b"s UID SEARCH SEEN\r\n";

#[test]
fn fetch_one_and_search_one_flag() {
    let store = load_mailbox();
    let mut session = Session::authenticated(store, vec!["acct".to_string()]);

    let select = push(&mut session, SELECT);
    assert_has(&select, b"50000 EXISTS");
    assert_has(&select, b"READ-ONLY");

    warm(&mut session, FETCH, assert_fetch);
    warm(&mut session, SEARCH, assert_search);

    let mut fetch = measure(&mut session, FETCH, assert_fetch);
    let mut search = measure(&mut session, SEARCH, assert_search);
    report("fetch", &mut fetch);
    report("search", &mut search);
}

fn load_mailbox() -> MemoryStore {
    let store = MemoryStore::new("");
    store.set_policy(bench_policy()).expect("policy");
    commit_list(&store);
    commit_mail(&store);
    store
}

const fn bench_policy() -> Policy {
    Policy {
        compact_every_commits: 100,
        compact_every_secs: u64::MAX / 4,
        prune_interval_secs: u64::MAX / 4,
        retention_secs: 100,
        max_pin_secs: 10,
    }
}

fn commit_list(store: &MemoryStore) {
    let state = JmapState::new("m0", "m1", "c1", "a1").expect("list state");
    let _ack = store
        .commit_mailbox_list("acct", &[inbox_row()], &state)
        .expect("list");
}

fn inbox_row() -> MailboxRow {
    MailboxRow {
        id: String::from("inbox"),
        name: String::from("Inbox"),
        role: Some(MailboxRole::Inbox),
        parent: None,
    }
}

fn commit_mail(store: &MemoryStore) {
    let state = JmapState::new("s1", "m1", "c1", "a1").expect("mail state");
    let mut batch = Vec::with_capacity(MESSAGES);
    for index in 0..MESSAGES {
        batch.push(one_mail(index));
    }
    let _ack = store
        .commit_mailbox("acct", "inbox", &batch, &state)
        .expect("mail");
}

fn one_mail(index: usize) -> MailIn {
    let flags = if index == 0 {
        vec![String::from(r"\Seen")]
    } else {
        Vec::new()
    };
    let body =
        format!("From: bench@example.com\r\nSubject: n{index}\r\n\r\nbench-body {index}\r\n");
    MailIn {
        jmap_id: format!("m{index:05}"),
        flags,
        internaldate: String::from(DATE),
        body: body.into_bytes(),
    }
}

fn warm(session: &mut Session<MemoryStore>, line: &[u8], check: fn(&[u8])) {
    for _ in 0..WARMUP {
        check(&push(session, line));
    }
}

fn measure(session: &mut Session<MemoryStore>, line: &[u8], check: fn(&[u8])) -> Vec<u128> {
    let mut times = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        let start = Instant::now();
        let bytes = black_box(push(session, line));
        let elapsed = start.elapsed().as_nanos();
        check(&bytes);
        times.push(elapsed);
    }
    times
}

fn push(session: &mut Session<MemoryStore>, line: &[u8]) -> Vec<u8> {
    session.push(line)
}

fn report(name: &str, times: &mut [u128]) {
    times.sort_unstable();
    let p50_ms = ms_text(percentile(times, 50));
    let p99_ms = ms_text(percentile(times, 99));
    println!("{name}_p50_ms={p50_ms}");
    println!("{name}_p99_ms={p99_ms}");
}

fn percentile(sorted: &[u128], percent: u128) -> u128 {
    let len = u128::try_from(sorted.len()).unwrap_or(0);
    if len == 0 {
        return 0;
    }
    let index = (percent * len).div_ceil(100).saturating_sub(1);
    let index = usize::try_from(index).unwrap_or(0);
    sorted[index.min(sorted.len() - 1)]
}

fn ms_text(nanos: u128) -> String {
    let micros = nanos / 1_000;
    let whole = micros / 1_000;
    let frac = micros % 1_000;
    format!("{whole}.{frac:03}")
}

fn assert_fetch(bytes: &[u8]) {
    assert_has(bytes, b"f OK fetch");
    assert_has(bytes, b"bench-body");
}

fn assert_search(bytes: &[u8]) {
    assert_has(bytes, b"s OK search");
    assert!(
        one_search_hit(bytes),
        "want one search id in {}",
        String::from_utf8_lossy(bytes)
    );
}

fn one_search_hit(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    let Some(line) = text.lines().find(|line| line.starts_with("* SEARCH ")) else {
        return false;
    };
    let mut ids = line["* SEARCH ".len()..].split_whitespace();
    let Some(id) = ids.next() else {
        return false;
    };
    id.bytes().all(|byte| byte.is_ascii_digit()) && ids.next().is_none()
}

fn assert_has(bytes: &[u8], needle: &[u8]) {
    assert!(
        has(bytes, needle),
        "missing {} in {}",
        String::from_utf8_lossy(needle),
        String::from_utf8_lossy(bytes)
    );
}

fn has(bytes: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > bytes.len() {
        return false;
    }
    bytes.windows(needle.len()).any(|window| window == needle)
}
