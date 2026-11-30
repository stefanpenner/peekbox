#![no_main]

use libfuzzer_sys::fuzz_target;
use peekbox_imap::Session;
use peekbox_store::{CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore, Policy};

fuzz_target!(|data: &[u8]| {
    let Some(store) = mailbox(data) else {
        return;
    };
    let mut session = Session::authenticated(store, vec!["acct".to_string()]);
    let _ = session.push(b"A1 SELECT INBOX\r\nA2 FETCH 1 (BODYSTRUCTURE)\r\n");
    let _ = session.poll_idle();
});

fn mailbox(body: &[u8]) -> Option<MemoryStore> {
    let store = MemoryStore::new("");
    store
        .set_policy(Policy {
            compact_every_commits: 100,
            compact_every_secs: u64::MAX / 4,
            prune_interval_secs: u64::MAX / 4,
            retention_secs: 100,
            max_pin_secs: 10,
        })
        .ok()?;
    let state = JmapState::new("e", "m", "c", "a").ok()?;
    let row = MailboxRow {
        id: "inbox".to_string(),
        name: "Inbox".to_string(),
        role: Some(MailboxRole::Inbox),
        parent: None,
    };
    let _ = store.commit_mailbox_list("acct", &[row], &state).ok()?;
    let mail = MailIn {
        jmap_id: "A".to_string(),
        flags: vec![r"\Seen".to_string()],
        internaldate: "2026-11-27T00:00:00Z".to_string(),
        body: body.to_vec(),
    };
    let _ = store
        .commit_mailbox("acct", "inbox", &[mail], &state)
        .ok()?;
    Some(store)
}
