//! Commit and prune limits from the storage contract.

use crate::error::Error;

/// Limits for compact and prune.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// Snapshot when this many commits already sit after the last snapshot.
    pub compact_every_commits: u64,
    /// Snapshot when the last snapshot is at least this old.
    pub compact_every_secs: u64,
    /// Prune when the last prune is at least this old.
    pub prune_interval_secs: u64,
    /// Delete a manifest only when it is older than this. Must exceed `max_pin_secs`.
    pub retention_secs: u64,
    /// A reader pin is shorter than retention.
    pub max_pin_secs: u64,
}

impl Policy {
    /// Defaults from the contract: 100 commits, 1 day, 1 day, 7 days, 1 day.
    #[must_use]
    pub const fn standard() -> Self {
        Self {
            compact_every_commits: 100,
            compact_every_secs: 86_400,
            prune_interval_secs: 86_400,
            retention_secs: 604_800,
            max_pin_secs: 86_400,
        }
    }

    /// Check `retention_secs > max_pin_secs`.
    ///
    /// # Errors
    ///
    /// Returns invalid when retention is not greater than the pin age.
    pub fn check(&self) -> Result<(), Error> {
        if self.retention_secs <= self.max_pin_secs {
            return Err(Error::invalid(
                "retention_secs must be greater than max_pin_secs",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Policy;

    #[test]
    fn standard_retention_is_longer_than_the_pin() {
        assert!(Policy::standard().check().is_ok());
    }

    #[test]
    fn short_retention_is_rejected() {
        let policy = Policy {
            retention_secs: 10,
            max_pin_secs: 10,
            ..Policy::standard()
        };
        assert!(policy.check().is_err());
    }
}
