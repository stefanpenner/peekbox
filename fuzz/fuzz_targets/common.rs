//! One in-memory mailbox shared by the session fuzz targets.

use std::sync::OnceLock;

use peekbox_imap::Session;
use peekbox_store::{CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore, Policy};

pub fn session() -> Session<MemoryStore> {
    Session::authenticated(store(), vec!["acct".to_string()])
}

fn store() -> MemoryStore {
    static STORE: OnceLock<MemoryStore> = OnceLock::new();
    STORE.get_or_init(build).clone()
}

fn build() -> MemoryStore {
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
    let state = JmapState::new("e", "m", "c", "a").expect("state");
    let row = MailboxRow {
        id: "inbox".to_string(),
        name: "Inbox".to_string(),
        role: Some(MailboxRole::Inbox),
        parent: None,
    };
    let _ = store
        .commit_mailbox_list("acct", &[row], &state)
        .expect("list");
    let mail = MailIn {
        jmap_id: "A".to_string(),
        flags: vec![r"\Seen".to_string()],
        internaldate: "2026-11-27T00:00:00Z".to_string(),
        body: b"From: Ada <ada@example.com>\r\nSubject: Hello\r\n\r\nBody text\r\n".to_vec(),
    };
    let _ = store
        .commit_mailbox("acct", "inbox", &[mail], &state)
        .expect("mail");
    store
}
