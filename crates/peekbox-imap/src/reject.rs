//! Write-command policy.

const WRITES: &[&str] = &[
    "append",
    "store",
    "copy",
    "move",
    "expunge",
    "create",
    "delete",
    "rename",
    "subscribe",
    "unsubscribe",
    "replace",
];

/// Report whether the command changes the mailbox.
///
/// The text is the command without the tag.
/// Leading and trailing spaces are ignored.
/// When the first atom is `UID`, the second atom is the verb.
/// `UID FETCH` and `UID SEARCH` are not writes.
#[must_use]
pub fn is_write(command: &str) -> bool {
    let mut atoms = command.split(' ').filter(|atom| !atom.is_empty());
    let Some(first) = atoms.next() else {
        return false;
    };
    let verb = if first.eq_ignore_ascii_case("uid") {
        let Some(second) = atoms.next() else {
            return false;
        };
        second
    } else {
        first
    };
    WRITES.iter().any(|write| verb.eq_ignore_ascii_case(write))
}

#[cfg(test)]
mod tests {
    use super::is_write;

    #[test]
    fn vectors_match_the_spec() {
        let file: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../spec/vectors/reject.json"
        )))
        .expect("reject json");
        for text in file["true"].as_array().expect("true") {
            let text = text.as_str().expect("text");
            assert!(is_write(text), "{text}");
        }
        for text in file["false"].as_array().expect("false") {
            let text = text.as_str().expect("text");
            assert!(!is_write(text), "{text}");
        }
    }

    #[test]
    fn a_trimmed_append_is_a_write() {
        assert!(is_write(" APPEND "));
        assert!(!is_write("UID"));
        assert!(!is_write(""));
    }
}
