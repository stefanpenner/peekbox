//! Resume tokens from confirm and snapshot manifests.

use crate::error::Error;
use crate::manifest::{JmapState, Kind};

/// One complete manifest the resume function may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeRow {
    /// Object key. Ties break toward the lowest key.
    pub key: String,
    /// Sequence number.
    pub seq: u64,
    /// Parent sequence.
    pub parent: u64,
    /// Manifest kind.
    pub kind: Kind,
    /// Tokens. A delta has none. A candidate has the four tokens.
    pub jmap_state: Option<JmapState>,
}

/// Resume result. A fork is not a token.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Resume {
    /// No candidate.
    Empty,
    /// Two candidates share a parent. The writer stops.
    Fork,
    /// Tokens from the highest sequence, then the lowest key.
    State(JmapState),
}

/// Pick sync tokens. A delta is not a candidate. A confirm whose parent is absent is not a candidate.
///
/// # Errors
///
/// This function does not fail. The `Result` lets callers use `?` with store errors.
pub fn sync_state(rows: &[ResumeRow]) -> Result<Resume, Error> {
    let candidates = candidates(rows);
    if candidates.is_empty() {
        return Ok(Resume::Empty);
    }
    if shared_parent(&candidates) {
        return Ok(Resume::Fork);
    }
    let chosen = candidates
        .into_iter()
        .max_by(|left, right| {
            left.seq
                .cmp(&right.seq)
                .then_with(|| right.key.cmp(&left.key))
        })
        .ok_or_else(|| Error::invalid("candidate set"))?;
    match chosen.jmap_state {
        Some(state) => Ok(Resume::State(state)),
        None => Ok(Resume::Empty),
    }
}

fn candidates(rows: &[ResumeRow]) -> Vec<ResumeRow> {
    rows.iter()
        .filter(|row| is_candidate(row, rows))
        .cloned()
        .collect()
}

fn is_candidate(row: &ResumeRow, rows: &[ResumeRow]) -> bool {
    if row.jmap_state.is_none() {
        return false;
    }
    match row.kind {
        Kind::Confirm => parent_is_present(row, rows),
        Kind::Snapshot => has_child(row, rows),
        Kind::Delta => false,
    }
}

fn parent_is_present(row: &ResumeRow, rows: &[ResumeRow]) -> bool {
    row.parent < row.seq && rows.iter().any(|other| other.seq == row.parent)
}

fn has_child(row: &ResumeRow, rows: &[ResumeRow]) -> bool {
    rows.iter()
        .any(|other| other.parent == row.seq && other.seq != row.seq)
}

fn shared_parent(rows: &[ResumeRow]) -> bool {
    for (index, row) in rows.iter().enumerate() {
        if rows
            .iter()
            .skip(index + 1)
            .any(|other| other.parent == row.parent)
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{sync_state, Resume, ResumeRow};
    use crate::manifest::{JmapState, Kind};

    fn state(email: &str) -> JmapState {
        JmapState::new(email, "m1", "c1", "a1").unwrap()
    }

    fn row(key: &str, seq: u64, parent: u64, kind: Kind, email: Option<&str>) -> ResumeRow {
        ResumeRow {
            key: key.to_string(),
            seq,
            parent,
            kind,
            jmap_state: email.map(state),
        }
    }

    #[test]
    fn resume_vector() {
        let base = [
            row("a", 1, 0, Kind::Snapshot, Some("s1")),
            row("b", 2, 1, Kind::Confirm, Some("s2")),
            row("child", 6, 4, Kind::Delta, None),
            row("d", 4, 2, Kind::Snapshot, Some("s4")),
        ];
        let got = sync_state(&base).unwrap();
        match got {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected state, got {other:?}"),
        }

        let mut forked = base.to_vec();
        forked.push(row("c", 3, 1, Kind::Confirm, Some("s3")));
        assert_eq!(sync_state(&forked).unwrap(), Resume::Fork);
        assert_eq!(
            sync_state(&[row("only", 3, 1, Kind::Delta, None)]).unwrap(),
            Resume::Empty
        );
        assert_eq!(sync_state(&[]).unwrap(), Resume::Empty);
    }

    #[test]
    fn confirm_without_parent_is_not_a_token() {
        let rows = [row("b", 2, 1, Kind::Confirm, Some("s2"))];
        assert_eq!(sync_state(&rows).unwrap(), Resume::Empty);
    }

    #[test]
    fn snapshot_without_child_is_not_a_token() {
        let rows = [row("a", 1, 0, Kind::Snapshot, Some("s1"))];
        assert_eq!(sync_state(&rows).unwrap(), Resume::Empty);
    }

    #[test]
    fn parent_seq_must_be_lower_than_confirm_seq() {
        let rows = [
            row("a", 5, 0, Kind::Delta, None),
            row("b", 4, 5, Kind::Confirm, Some("s2")),
        ];
        assert_eq!(sync_state(&rows).unwrap(), Resume::Empty);
    }
}
