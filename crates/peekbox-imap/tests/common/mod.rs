#![allow(dead_code)]

use peekbox_imap::Session;
use peekbox_store::{CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore, Policy};

pub const DATE_A: &str = "2026-11-27T00:00:00Z";
pub const DATE_B: &str = "2026-11-28T00:00:00Z";

pub const RAW_A: &[u8] = b"From: Ada <ada@example.com>\r\nSubject: Hello\r\nDate: Fri, 27 Nov 2026 00:00:00 +0000\r\n\r\nBody text\r\n";
pub const RAW_B: &[u8] = b"Subject: Other\r\n\r\nzzz\r\n";

pub fn open_store() -> MemoryStore {
    let store = MemoryStore::new("");
    store
        .set_policy(Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 100,
            max_pin_secs: 10,
        })
        .expect("policy");
    store
}

pub fn state(token: &str) -> JmapState {
    JmapState::new(token, "m1", "c1", "a1").expect("state")
}

pub fn inbox_row() -> MailboxRow {
    MailboxRow {
        id: "inbox".to_string(),
        name: "Inbox".to_string(),
        role: Some(MailboxRole::Inbox),
    }
}

pub fn mail(id: &str, flags: &[&str], date: &str, body: &[u8]) -> MailIn {
    MailIn {
        jmap_id: id.to_string(),
        flags: flags.iter().map(|flag| (*flag).to_string()).collect(),
        internaldate: date.to_string(),
        body: body.to_vec(),
    }
}

pub fn commit_list(store: &MemoryStore, account: &str, token: &str) {
    let _ = store
        .commit_mailbox_list(account, &[inbox_row()], &state(token))
        .expect("list");
}

pub fn two_mail_store() -> MemoryStore {
    let store = open_store();
    commit_list(&store, "acct", "m0");
    let _ = store
        .commit_mailbox(
            "acct",
            "inbox",
            &[
                mail("A", &[], DATE_A, RAW_A),
                mail("B", &[r"\Seen"], DATE_B, RAW_B),
            ],
            &state("s1"),
        )
        .expect("mail");
    store
}

pub fn partial_store() -> MemoryStore {
    let store = open_store();
    commit_list(&store, "acct", "m0");
    let _ = store
        .commit_mailbox(
            "acct",
            "inbox",
            &[mail("A", &[], DATE_A, b"abcdef")],
            &state("s1"),
        )
        .expect("partial");
    store
}

pub fn two_account_store() -> MemoryStore {
    let store = open_store();
    commit_list(&store, "acct", "m0");
    commit_list(&store, "other", "m1");
    let _ = store
        .commit_mailbox(
            "acct",
            "inbox",
            &[mail("A", &[], DATE_A, b"a\r\n")],
            &state("s1"),
        )
        .expect("acct");
    let _ = store
        .commit_mailbox(
            "other",
            "inbox",
            &[mail("B", &[], DATE_A, b"b\r\n")],
            &state("s2"),
        )
        .expect("other");
    store
}

pub fn session(store: MemoryStore) -> Session<MemoryStore> {
    Session::authenticated(store, vec!["acct".to_string()])
}

pub fn accounts(store: MemoryStore, accounts: Vec<String>) -> Session<MemoryStore> {
    Session::authenticated(store, accounts)
}

pub fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn cmd(session: &mut Session<MemoryStore>, line: &str) -> String {
    text_of(&session.push(line.as_bytes()))
}

pub fn must_contain(text: &str, needle: &str) {
    assert!(text.contains(needle), "{text}");
}
