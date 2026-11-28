//! One JMAP state stub for store tests.

use crate::manifest::JmapState;

pub(crate) fn state(email: &str) -> JmapState {
    JmapState::new(email, "m1", "c1", "a1").unwrap()
}
