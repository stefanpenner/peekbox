//! Shared JMAP state and one seen hello entry for store tests.

use crate::manifest::{Entry, JmapState};

pub(crate) const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

pub(crate) fn state(email: &str) -> JmapState {
    JmapState::new(email, "m1", "c1", "a1").unwrap()
}

pub(crate) fn entry(uid: u32, id: &str) -> Entry {
    Entry {
        uid,
        blob: HELLO.to_string(),
        flags: vec!["\\Seen".to_string()],
        internaldate: "2026-11-27T00:00:00Z".to_string(),
        size: 5,
        jmap_id: id.to_string(),
    }
}
