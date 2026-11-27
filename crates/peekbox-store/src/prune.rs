//! Select manifest keys that are old enough to delete.

use std::collections::BTreeSet;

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
    /// `jmap_id`s on this manifest.
    pub jmap_ids: Vec<String>,
}

/// Keys old enough to delete whose ids all sit on the retained snapshot.
///
/// # Errors
///
/// This function does not fail. The `Result` matches the store error type used by callers
/// that chain it. It returns `Ok` for every input.
///
/// The result never contains the retained snapshot, a newer key, or a manifest that holds an
/// id the snapshot lacks.
pub fn select_prune(
    records: &[PruneRecord],
    retained_seq: u64,
    retained_ids: &BTreeSet<String>,
    now_unix: u64,
    retention_secs: u64,
) -> Result<Vec<String>, Error> {
    let mut keys = Vec::new();
    for record in records {
        if record.seq >= retained_seq {
            continue;
        }
        let age = now_unix.saturating_sub(record.written_unix);
        if age <= retention_secs {
            continue;
        }
        if !record.jmap_ids.iter().all(|id| retained_ids.contains(id)) {
            continue;
        }
        keys.push(record.key.clone());
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::{select_prune, PruneRecord};

    fn rec(key: &str, seq: u64, written_unix: u64, ids: &[&str]) -> PruneRecord {
        PruneRecord {
            key: key.to_string(),
            seq,
            written_unix,
            jmap_ids: ids.iter().map(|id| (*id).to_string()).collect(),
        }
    }

    fn retained() -> BTreeSet<String> {
        BTreeSet::from(["A".to_string()])
    }

    #[test]
    fn prune_vector() {
        let records = [
            rec("a", 9, 800, &["A"]),
            rec("b", 9, 950, &["A"]),
            rec("c", 10, 100, &["A"]),
            rec("d", 11, 100, &["A"]),
            rec("e", 1, 0, &["A"]),
            rec("f", 1, 0, &["Z"]),
        ];
        let selected = select_prune(&records, 10, &retained(), 1000, 100).unwrap();
        assert_eq!(selected, vec!["a".to_string(), "e".to_string()]);
    }

    #[test]
    fn future_write_is_not_selected() {
        let records = [rec("a", 1, 5000, &["A"])];
        let selected = select_prune(&records, 10, &retained(), 1000, 1).unwrap();
        assert!(selected.is_empty());
    }
}
