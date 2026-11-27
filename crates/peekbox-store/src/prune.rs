//! Select manifest keys that are old enough to delete.

use crate::error::Error;

/// One manifest the selector may return.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PruneRecord {
    /// Object key.
    pub key: String,
    /// Manifest sequence.
    pub seq: u64,
    /// Write time in unix seconds.
    pub written_unix: u64,
}

/// Keys with `seq < retained_seq` and age strictly greater than `retention_secs`.
///
/// # Errors
///
/// This function does not fail. The `Result` matches the store error type used by callers
/// that chain it. It returns `Ok` for every input.
///
/// The result never contains the retained snapshot and never contains `seq >= retained_seq`.
pub fn select_prune(
    records: &[PruneRecord],
    retained_seq: u64,
    now_unix: u64,
    retention_secs: u64,
) -> Result<Vec<String>, Error> {
    let mut keys = Vec::new();
    for record in records {
        if record.seq >= retained_seq {
            continue;
        }
        let age = now_unix.saturating_sub(record.written_unix);
        if age > retention_secs {
            keys.push(record.key.clone());
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::{select_prune, PruneRecord};

    fn rec(key: &str, seq: u64, written_unix: u64) -> PruneRecord {
        PruneRecord {
            key: key.to_string(),
            seq,
            written_unix,
        }
    }

    #[test]
    fn prune_vector() {
        let records = [
            rec("a", 9, 800),
            rec("b", 9, 950),
            rec("c", 10, 100),
            rec("d", 11, 100),
            rec("e", 1, 0),
        ];
        let selected = select_prune(&records, 10, 1000, 100).unwrap();
        assert_eq!(selected, vec!["a".to_string(), "e".to_string()]);
    }

    #[test]
    fn future_write_is_not_selected() {
        let records = [rec("a", 1, 5000)];
        let selected = select_prune(&records, 10, 1000, 1).unwrap();
        assert!(selected.is_empty());
    }
}
