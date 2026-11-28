//! One store policy for peekbox-imap tests. Retention stays above the pin.

#![cfg(test)]

use peekbox_store::Policy;

#[must_use]
pub const fn policy() -> Policy {
    Policy {
        compact_every_commits: 100,
        compact_every_secs: u64::MAX / 4,
        prune_interval_secs: u64::MAX / 4,
        retention_secs: 100,
        max_pin_secs: 10,
    }
}
