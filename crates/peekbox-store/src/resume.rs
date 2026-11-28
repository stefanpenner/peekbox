//! Resume tokens from confirm and snapshot manifests.
//! A parent compare stays inside one tree. Mail, the mailbox list, and contacts do not share sequences.

use std::collections::BTreeSet;

use crate::error::Error;
use crate::manifest::{JmapState, Kind};

/// One complete manifest the resume function may see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResumeRow {
    /// Tree name. Mail uses `mail/{mailbox}`. The list uses `mailboxes`. Contacts use `contacts`.
    pub tree: String,
    /// Object key. Ties break toward the lowest key.
    pub key: String,
    /// Sequence number. It is compared only with rows in the same tree.
    pub seq: u64,
    /// Parent sequence in the same tree.
    pub parent: u64,
    /// Manifest kind.
    pub kind: Kind,
    /// Tokens. A delta has none. A candidate has the four tokens.
    pub jmap_state: Option<JmapState>,
    /// Write time. Across trees, a later write wins.
    pub written_unix: u64,
}

/// Resume result. A fork is not a token.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub enum Resume {
    /// No candidate.
    Empty,
    /// Two candidates share a parent. The writer stops.
    Fork,
    /// Tokens from one tree, then the newest write across trees.
    State(JmapState),
}

/// Pick sync tokens. A delta is not a candidate. A confirm whose parent is absent is not a candidate.
///
/// Parents are compared inside one tree. Two trees may both use parent 1. That is not a fork.
/// A confirm and the next snapshot may share a parent. That pair is one chain.
/// A delta with that parent and a child is a fork. A delta with no child is not.
/// A snapshot with no child is not a fork. Two snapshots that each have a child are a fork.
/// Two confirms that share a parent are a fork.
///
/// # Errors
///
/// This function does not fail. The `Result` lets callers use `?` with store errors.
pub fn sync_state(rows: &[ResumeRow]) -> Result<Resume, Error> {
    let mut names = BTreeSet::new();
    for row in rows {
        names.insert(row.tree.as_str());
    }
    let mut winners = Vec::new();
    for name in names {
        let group: Vec<&ResumeRow> = rows.iter().filter(|row| row.tree == name).collect();
        match one_tree(&group)? {
            TreePick::Empty => {}
            TreePick::Fork => return Ok(Resume::Fork),
            TreePick::Row(row) => winners.push(row),
        }
    }
    let chosen = winners.into_iter().max_by(|left, right| {
        left.written_unix
            .cmp(&right.written_unix)
            .then_with(|| right.key.cmp(&left.key))
    });
    match chosen.and_then(|row| row.jmap_state.clone()) {
        Some(state) => Ok(Resume::State(state)),
        None => Ok(Resume::Empty),
    }
}

enum TreePick<'a> {
    Empty,
    Fork,
    Row(&'a ResumeRow),
}

fn one_tree<'a>(rows: &[&'a ResumeRow]) -> Result<TreePick<'a>, Error> {
    let candidates = candidates(rows);
    if candidates.is_empty() {
        return Ok(TreePick::Empty);
    }
    if shared_parent(&candidates, rows) {
        return Ok(TreePick::Fork);
    }
    let chosen = candidates
        .into_iter()
        .max_by(|left, right| {
            left.seq
                .cmp(&right.seq)
                .then_with(|| right.key.cmp(&left.key))
        })
        .ok_or_else(|| Error::invalid("candidate set"))?;
    Ok(TreePick::Row(chosen))
}

fn candidates<'a>(rows: &[&'a ResumeRow]) -> Vec<&'a ResumeRow> {
    rows.iter()
        .copied()
        .filter(|row| is_candidate(row, rows))
        .collect()
}

fn is_candidate(row: &ResumeRow, rows: &[&ResumeRow]) -> bool {
    if row.jmap_state.is_none() {
        return false;
    }
    match row.kind {
        Kind::Confirm => parent_is_present(row, rows),
        Kind::Snapshot => has_child(row, rows),
        Kind::Delta => false,
    }
}

fn parent_is_present(row: &ResumeRow, rows: &[&ResumeRow]) -> bool {
    row.parent < row.seq && rows.iter().any(|other| other.seq == row.parent)
}

fn has_child(row: &ResumeRow, rows: &[&ResumeRow]) -> bool {
    rows.iter()
        .any(|other| other.parent == row.seq && other.seq != row.seq)
}

fn shared_parent(candidates: &[&ResumeRow], tree: &[&ResumeRow]) -> bool {
    let mut seen = BTreeSet::new();
    for row in candidates {
        if !seen.insert(row.parent) {
            continue;
        }
        let shared = candidates
            .iter()
            .filter(|other| other.parent == row.parent)
            .count()
            > 1;
        if shared && !one_chain(tree, row.parent) {
            return true;
        }
    }
    false
}

fn one_chain(rows: &[&ResumeRow], parent: u64) -> bool {
    let mut confirm = None;
    let mut snapshot = None;
    for row in rows {
        if row.parent != parent {
            continue;
        }
        match row.kind {
            Kind::Confirm if confirm.is_none() => confirm = Some(*row),
            Kind::Snapshot if has_child(row, rows) && snapshot.is_none() => snapshot = Some(*row),
            Kind::Delta | Kind::Snapshot if !has_child(row, rows) => {}
            Kind::Confirm | Kind::Snapshot | Kind::Delta => return false,
        }
    }
    match (confirm, snapshot) {
        (Some(confirm), Some(snapshot)) => snapshot.seq > confirm.seq,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{sync_state, Resume, ResumeRow};
    use crate::manifest::{JmapState, Kind};
    use crate::test_state::state;

    fn row(key: &str, seq: u64, parent: u64, kind: Kind, email: Option<&str>) -> ResumeRow {
        ResumeRow {
            tree: "mail".to_string(),
            key: key.to_string(),
            seq,
            parent,
            kind,
            jmap_state: email.map(state),
            written_unix: 0,
        }
    }

    fn row_in(
        tree: &str,
        key: &str,
        seq: u64,
        parent: u64,
        kind: Kind,
        email: Option<&str>,
        written_unix: u64,
    ) -> ResumeRow {
        ResumeRow {
            tree: tree.to_string(),
            written_unix,
            ..row(key, seq, parent, kind, email)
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

    #[test]
    fn the_same_parent_in_two_trees_is_not_a_fork() {
        let rows = [
            row_in("mail/box", "a", 1, 0, Kind::Snapshot, Some("s1"), 1),
            row_in("mail/box", "b", 2, 1, Kind::Confirm, Some("s1"), 1),
            row_in("mail/other", "c", 1, 0, Kind::Snapshot, Some("s2"), 2),
            row_in("mail/other", "d", 2, 1, Kind::Confirm, Some("s2"), 2),
        ];
        match sync_state(&rows).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s2"),
            other => panic!("expected state, got {other:?}"),
        }
        let mut forked = rows.to_vec();
        forked.push(row_in("mail/box", "e", 3, 1, Kind::Confirm, Some("s3"), 3));
        assert_eq!(sync_state(&forked).unwrap(), Resume::Fork);
    }

    #[test]
    fn a_confirmed_parent_snapshot_is_not_a_fork() {
        let rows = [
            row("parent", 1, 0, Kind::Snapshot, Some("s1")),
            row("child", 2, 1, Kind::Snapshot, Some("s2")),
            row("stamp", 3, 2, Kind::Confirm, Some("s2")),
        ];
        match sync_state(&rows).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s2"),
            other => panic!("expected state, got {other:?}"),
        }
    }

    #[test]
    fn a_linear_snapshot_chain_is_not_a_fork() {
        let chain = [
            row("a", 1, 0, Kind::Snapshot, Some("s1")),
            row("b", 2, 1, Kind::Confirm, Some("s2")),
            row("c", 3, 1, Kind::Snapshot, Some("s3")),
            row("d", 4, 3, Kind::Confirm, Some("s4")),
        ];
        match sync_state(&chain).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected the highest token, got {other:?}"),
        }

        let list = [
            row_in("mailboxes", "a", 1, 0, Kind::Snapshot, Some("s1"), 1),
            row_in("mailboxes", "b", 2, 1, Kind::Confirm, Some("s2"), 1),
            row_in("mailboxes", "c", 3, 1, Kind::Snapshot, Some("s3"), 1),
            row_in("mailboxes", "d", 4, 3, Kind::Confirm, Some("s4"), 1),
        ];
        match sync_state(&list).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected the list token, got {other:?}"),
        }

        let mut forked = chain.to_vec();
        forked.push(row("e", 5, 1, Kind::Confirm, Some("s5")));
        assert_eq!(sync_state(&forked).unwrap(), Resume::Fork);

        let mut branched = chain.to_vec();
        branched.push(row("f", 6, 1, Kind::Snapshot, Some("s6")));
        branched.push(row("g", 7, 6, Kind::Confirm, Some("s7")));
        assert_eq!(sync_state(&branched).unwrap(), Resume::Fork);

        let mut loose = chain.to_vec();
        loose.push(row("loose", 5, 1, Kind::Delta, None));
        match sync_state(&loose).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected the chain token, got {other:?}"),
        }
    }

    #[test]
    fn a_confirmed_delta_on_the_chain_parent_is_a_fork() {
        let rows = [
            row("a", 1, 0, Kind::Snapshot, Some("s1")),
            row("b", 2, 1, Kind::Confirm, Some("s2")),
            row("c", 3, 1, Kind::Delta, None),
            row("d", 4, 3, Kind::Confirm, Some("s4")),
            row("e", 5, 1, Kind::Snapshot, Some("s5")),
            row("f", 6, 5, Kind::Confirm, Some("s6")),
        ];
        assert_eq!(sync_state(&rows).unwrap(), Resume::Fork);
    }

    #[test]
    fn a_snapshot_with_no_child_is_not_a_fork() {
        let rows = [
            row("a", 1, 0, Kind::Snapshot, Some("s1")),
            row("b", 2, 1, Kind::Confirm, Some("s2")),
            row("c", 3, 1, Kind::Snapshot, Some("s3")),
            row("e", 5, 1, Kind::Snapshot, Some("s4")),
            row("f", 6, 5, Kind::Confirm, Some("s4")),
        ];
        match sync_state(&rows).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected the highest token, got {other:?}"),
        }

        let later = [
            row("a", 1, 0, Kind::Snapshot, Some("s1")),
            row("b", 2, 1, Kind::Confirm, Some("s2")),
            row("e", 5, 1, Kind::Snapshot, Some("s4")),
            row("f", 6, 5, Kind::Confirm, Some("s4")),
            row("c", 3, 1, Kind::Snapshot, Some("s3")),
        ];
        match sync_state(&later).unwrap() {
            Resume::State(tokens) => assert_eq!(tokens.email(), "s4"),
            other => panic!("expected the highest token, got {other:?}"),
        }
    }

    fn kind_from(value: &serde_json::Value) -> Kind {
        match value.as_str().expect("kind") {
            "delta" => Kind::Delta,
            "snapshot" => Kind::Snapshot,
            "confirm" => Kind::Confirm,
            other => panic!("kind {other}"),
        }
    }

    fn row_from(value: &serde_json::Value) -> ResumeRow {
        let jmap_state = value.get("email").map(|email| {
            JmapState::new(
                email.as_str().expect("email"),
                value["mailbox"].as_str().expect("mailbox"),
                value["contact_card"].as_str().expect("contact_card"),
                value["address_book"].as_str().expect("address_book"),
            )
            .expect("tokens")
        });
        ResumeRow {
            tree: "mail".to_string(),
            key: value["key"].as_str().expect("key").to_string(),
            seq: value["seq"].as_u64().expect("seq"),
            parent: value["parent"].as_u64().expect("parent"),
            kind: kind_from(&value["kind"]),
            jmap_state,
            written_unix: value
                .get("written_unix")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0),
        }
    }

    fn rows_from(value: &serde_json::Value) -> Vec<ResumeRow> {
        value
            .as_array()
            .expect("records")
            .iter()
            .map(row_from)
            .collect()
    }

    fn expect_resume(got: &Resume, expect: &serde_json::Value) {
        match expect.as_str() {
            Some("fork") => assert_eq!(*got, Resume::Fork),
            Some("none") => assert_eq!(*got, Resume::Empty),
            Some(other) => panic!("result {other}"),
            None => {
                assert_eq!(expect["kind"].as_str(), Some("token"));
                match got {
                    Resume::State(state) => {
                        assert_eq!(state.email(), expect["email"].as_str().expect("email"));
                        assert_eq!(
                            state.mailbox(),
                            expect["mailbox"].as_str().expect("mailbox")
                        );
                        assert_eq!(
                            state.contact_card(),
                            expect["contact_card"].as_str().expect("contact_card")
                        );
                        assert_eq!(
                            state.address_book(),
                            expect["address_book"].as_str().expect("address_book")
                        );
                    }
                    Resume::Fork => panic!("expected token, got fork"),
                    Resume::Empty => panic!("expected token, got none"),
                }
            }
        }
    }

    #[test]
    fn resume_json() {
        let file: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../spec/vectors/resume.json"
        )))
        .expect("resume json");
        let newest = rows_from(&file["newest"]["records"]);
        expect_resume(
            &sync_state(&newest).expect("newest"),
            &file["newest"]["result"],
        );

        let mut forked = newest.clone();
        forked.push(row_from(&file["fork"]["extra"]));
        expect_resume(&sync_state(&forked).expect("fork"), &file["fork"]["result"]);

        // The case names no rows. The input is the delta rows from newest.
        let deltas: Vec<ResumeRow> = newest
            .iter()
            .filter(|row| row.kind == Kind::Delta)
            .cloned()
            .collect();
        expect_resume(
            &sync_state(&deltas).expect("delta_only"),
            &file["delta_only"]["result"],
        );
        expect_resume(&sync_state(&[]).expect("empty"), &file["empty"]["result"]);
    }
}
