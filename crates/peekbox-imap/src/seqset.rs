//! Sequence-set parse and resolve.

use std::collections::BTreeSet;

use imap_codec::imap_types::sequence::{SeqOrUid, Sequence, SequenceSet};

/// One end of a sequence range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    /// A decimal number with no leading zero.
    Num(u32),
    /// The highest existing number.
    Star,
}

/// One sequence-set item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqRange {
    /// A single bound.
    One(Bound),
    /// An inclusive span.
    Span(Bound, Bound),
}

/// Parse a sequence set.
///
/// The text is one or more items separated by a comma.
/// An item is a bound or `bound:bound`.
/// A bound is `*` or a decimal with no leading zero.
/// The number is not zero and it fits in `u32`.
#[must_use]
pub fn parse_set(text: &str) -> Option<Vec<SeqRange>> {
    if text.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    for part in text.split(',') {
        ranges.push(parse_item(part)?);
    }
    Some(ranges)
}

/// Resolve sequence numbers in `1..=count`.
///
/// A star is `count` when `count` is at least 1.
/// A star with count 0 adds nothing.
/// Numbers outside the mailbox are dropped.
/// The result is sorted and unique.
#[must_use]
pub fn resolve_sequence(ranges: &[SeqRange], count: u32) -> Vec<u32> {
    let mut picked = BTreeSet::new();
    for range in ranges {
        let Some((start, end)) = pair(*range, |bound| seq_bound(bound, count)) else {
            continue;
        };
        insert_span(&mut picked, start, end, count);
    }
    picked.into_iter().collect()
}

/// Resolve wire uids that occur in `uids`.
///
/// A star is the last uid when `uids` is not empty.
/// Numbers that are not in `uids` are dropped.
/// The result is sorted and unique.
#[must_use]
pub fn resolve_uids(ranges: &[SeqRange], uids: &[u32]) -> Vec<u32> {
    let mut picked = BTreeSet::new();
    for range in ranges {
        let Some((start, end)) = pair(*range, |bound| uid_bound(bound, uids)) else {
            continue;
        };
        let lo = start.min(end);
        let hi = start.max(end);
        for uid in uids {
            if *uid >= lo && *uid <= hi {
                picked.insert(*uid);
            }
        }
    }
    picked.into_iter().collect()
}

pub(crate) fn from_sequence_set(set: &SequenceSet) -> Vec<SeqRange> {
    set.0.as_ref().iter().map(range_from).collect()
}

fn parse_item(text: &str) -> Option<SeqRange> {
    let Some((left, right)) = text.split_once(':') else {
        return Some(SeqRange::One(parse_bound(text)?));
    };
    if right.contains(':') {
        return None;
    }
    Some(SeqRange::Span(parse_bound(left)?, parse_bound(right)?))
}

fn parse_bound(text: &str) -> Option<Bound> {
    if text == "*" {
        return Some(Bound::Star);
    }
    if text.is_empty() || text.starts_with('0') || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(Bound::Num(text.parse().ok()?))
}

fn pair(range: SeqRange, bound: impl Fn(Bound) -> Option<u32>) -> Option<(u32, u32)> {
    match range {
        SeqRange::One(one) => {
            let value = bound(one)?;
            Some((value, value))
        }
        SeqRange::Span(left, right) => Some((bound(left)?, bound(right)?)),
    }
}

fn seq_bound(bound: Bound, count: u32) -> Option<u32> {
    match bound {
        Bound::Star if count == 0 => None,
        Bound::Star => Some(count),
        Bound::Num(number) => Some(number),
    }
}

fn uid_bound(bound: Bound, uids: &[u32]) -> Option<u32> {
    match bound {
        Bound::Star => uids.last().copied(),
        Bound::Num(number) => Some(number),
    }
}

fn insert_span(picked: &mut BTreeSet<u32>, start: u32, end: u32, count: u32) {
    if count == 0 {
        return;
    }
    let mut number = start.min(end).max(1);
    let hi = start.max(end).min(count);
    while number <= hi {
        picked.insert(number);
        if number == hi {
            break;
        }
        number += 1;
    }
}

fn range_from(sequence: &Sequence) -> SeqRange {
    match sequence {
        Sequence::Single(bound) => SeqRange::One(bound_from(*bound)),
        Sequence::Range(left, right) => SeqRange::Span(bound_from(*left), bound_from(*right)),
    }
}

fn bound_from(bound: SeqOrUid) -> Bound {
    match bound {
        SeqOrUid::Asterisk => Bound::Star,
        SeqOrUid::Value(number) => Bound::Num(number.get()),
    }
}

#[cfg(test)]
mod tests {
    use super::{parse_set, resolve_sequence, resolve_uids};

    fn nums(value: &serde_json::Value) -> Vec<u32> {
        value
            .as_array()
            .expect("array")
            .iter()
            .map(|item| u32::try_from(item.as_u64().expect("number")).expect("u32"))
            .collect()
    }

    #[test]
    fn vectors_match_the_spec() {
        let file: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../spec/vectors/seqset.json"
        )))
        .expect("seqset json");
        let count = u32::try_from(file["count"].as_u64().expect("count")).expect("count");
        let file_uids = nums(&file["uids"]);
        for case in file["cases"].as_array().expect("cases") {
            let text = case["text"].as_str().expect("text");
            if case.get("parse").is_some() {
                assert!(parse_set(text).is_none(), "{text}");
                continue;
            }
            let parsed = parse_set(text).unwrap_or_else(|| panic!("{text}"));
            if let Some(expect) = case.get("sequences") {
                let n = case
                    .get("count")
                    .and_then(serde_json::Value::as_u64)
                    .map_or(count, |value| u32::try_from(value).expect("count"));
                assert_eq!(resolve_sequence(&parsed, n), nums(expect), "{text}");
            }
            if let Some(expect) = case.get("uids_of_sequences") {
                let seqs = resolve_sequence(&parsed, count);
                let got: Vec<u32> = seqs
                    .iter()
                    .map(|seq| file_uids[usize::try_from(*seq).expect("seq") - 1])
                    .collect();
                assert_eq!(got, nums(expect), "{text}");
            }
            if let Some(expect) = case.get("uids") {
                let input = case
                    .get("uids_input")
                    .map_or_else(|| file_uids.clone(), nums);
                assert_eq!(resolve_uids(&parsed, &input), nums(expect), "{text}");
            }
        }
    }

    #[test]
    fn extra_bounds_follow_the_grammar() {
        assert!(parse_set("01").is_none());
        let max_num = parse_set("4294967295");
        assert!(max_num.is_some(), "4294967295 parsed as {max_num:?}");
        let max_span = parse_set("1:4294967295");
        assert!(max_span.is_some(), "1:4294967295 parsed as {max_span:?}");
        let star = parse_set("*");
        assert!(star.is_some(), "* parsed as {star:?}");
        let nasty = [
            "",
            "0",
            "00",
            "1:",
            ":1",
            "1,",
            ",",
            "**",
            "1,,2",
            "4294967296",
            "1:2:3",
            " 1",
            "1 ",
            "9999999999999999999999999999999999999999",
        ];
        for text in nasty {
            let parsed = parse_set(text);
            assert!(parsed.is_none(), "{text} parsed as {parsed:?}");
        }
    }
}
