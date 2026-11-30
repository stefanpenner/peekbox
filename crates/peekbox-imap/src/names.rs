//! Wire names for mailboxes. INBOX is one mailbox: the role, or the only name INBOX.
//! A child name is the parent chain joined by `/`. A `/` inside one leaf becomes `_`.
//! LIST sends the finished name as modified UTF-7. Commands decode that form.

use std::collections::{BTreeMap, BTreeSet};

use imap_codec::imap_types::mailbox::{ListMailbox, Mailbox};
use peekbox_store::{Error, MailboxRole, MailboxRow, ReadStore};

pub(crate) struct BoxName {
    pub account: String,
    pub id: String,
    pub wire: String,
    stored: String,
    pub inbox: bool,
    children: bool,
    role: Option<MailboxRole>,
}

impl BoxName {
    /// `\HasChildren` or `\HasNoChildren`, plus the role flag when the role is set.
    pub(crate) fn attributes(&self) -> Vec<&'static str> {
        let mut attrs = Vec::with_capacity(2);
        if self.children {
            attrs.push("\\HasChildren");
        } else {
            attrs.push("\\HasNoChildren");
        }
        if let Some(flag) = role_attribute(self.role) {
            attrs.push(flag);
        }
        attrs
    }
}

fn role_attribute(role: Option<MailboxRole>) -> Option<&'static str> {
    match role {
        Some(MailboxRole::Inbox) => Some("\\Inbox"),
        Some(MailboxRole::Archive) => Some("\\Archive"),
        Some(MailboxRole::Drafts) => Some("\\Drafts"),
        Some(MailboxRole::Sent) => Some("\\Sent"),
        Some(MailboxRole::Junk) => Some("\\Junk"),
        Some(MailboxRole::Trash) => Some("\\Trash"),
        None => None,
    }
}

pub(crate) fn list_boxes<S: ReadStore + ?Sized>(
    store: &S,
    accounts: &[String],
) -> Result<Vec<BoxName>, Error> {
    let multi = accounts.len() > 1;
    let mut boxes = Vec::new();
    for account in accounts {
        let list = store.load_mailbox_list(account)?;
        boxes.extend(account_boxes(account, list.rows, multi));
    }
    Ok(boxes)
}

pub(crate) fn find<'a>(boxes: &'a [BoxName], asked: &str) -> Option<&'a BoxName> {
    let (prefix, last) = split_leaf(asked);
    if last.eq_ignore_ascii_case("INBOX") {
        if prefix.is_empty() {
            return one(boxes.iter().filter(|item| item.inbox));
        }
        return one(boxes
            .iter()
            .filter(|item| item.inbox && split_leaf(&item.wire).0 == prefix));
    }
    if let Some(hit) = boxes.iter().find(|item| item.wire == asked) {
        return Some(hit);
    }
    one(boxes.iter().filter(|item| item.stored == asked))
}

fn account_boxes(account: &str, rows: Vec<MailboxRow>, multi: bool) -> Vec<BoxName> {
    let owner = inbox_owner(&rows);
    let leaves = assign_leaves(&rows, owner.as_deref());
    let paths = wire_paths(&rows, &leaves);
    let kids = child_ids(&rows);
    let boxes = rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let owns = owner.as_deref() == Some(row.id.as_str());
            let children = kids.contains(row.id.as_str());
            BoxName {
                account: account.to_string(),
                id: row.id,
                wire: join_name(account, &paths[index], multi),
                stored: join_name(account, &row.name, multi),
                inbox: owns,
                children,
                role: row.role,
            }
        })
        .collect::<Vec<_>>();
    debug_assert!(
        boxes.iter().all(|item| !item.attributes().is_empty()),
        "every mailbox has a child flag"
    );
    boxes
}

fn assign_leaves(rows: &[MailboxRow], owner: Option<&str>) -> Vec<String> {
    let mut leaves = Vec::with_capacity(rows.len());
    let mut renamed = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        if owner == Some(row.id.as_str()) {
            leaves.push("INBOX".to_string());
            continue;
        }
        if inbox_name(&row.name) {
            leaves.push(String::new());
            renamed.push(index);
            continue;
        }
        leaves.push(flat_leaf(&row.name));
    }
    number_siblings(rows, &mut leaves);
    if renamed.is_empty() {
        return leaves;
    }
    let mut used = taken_leaves(&leaves);
    for index in renamed {
        leaves[index] = free_leaf(&rows[index].id, &mut used);
    }
    leaves
}

fn flat_leaf(name: &str) -> String {
    name.replace('/', "_")
}

fn number_siblings(rows: &[MailboxRow], leaves: &mut [String]) {
    let mut order: Vec<usize> = (0..rows.len())
        .filter(|&index| !leaves[index].is_empty())
        .collect();
    order.sort_by(|&left, &right| {
        rows[left].parent.cmp(&rows[right].parent).then_with(|| {
            leaves[left]
                .cmp(&leaves[right])
                .then_with(|| rows[left].id.cmp(&rows[right].id))
        })
    });
    let mut groups = Vec::new();
    let mut start = 0;
    while start < order.len() {
        let mut end = start + 1;
        while end < order.len() && same_sibling(rows, leaves, order[start], order[end]) {
            end += 1;
        }
        groups.push((start, end));
        start = end;
    }
    let mut taken: BTreeMap<Option<String>, BTreeSet<String>> = BTreeMap::new();
    for &(start, _) in &groups {
        let parent = rows[order[start]].parent.clone();
        taken
            .entry(parent)
            .or_default()
            .insert(leaves[order[start]].clone());
    }
    for (start, end) in groups {
        if end <= start + 1 {
            continue;
        }
        let parent = rows[order[start]].parent.clone();
        let base = leaves[order[start]].clone();
        let used = taken.entry(parent).or_default();
        for index in order[start + 1..end].iter().copied() {
            leaves[index] = next_free(&base, used);
        }
    }
}

fn next_free(base: &str, used: &mut BTreeSet<String>) -> String {
    let mut number = 2;
    loop {
        let candidate = format!("{base} ({number})");
        number += 1;
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
}

fn same_sibling(rows: &[MailboxRow], leaves: &[String], left: usize, right: usize) -> bool {
    rows[left].parent == rows[right].parent && leaves[left] == leaves[right]
}

fn taken_leaves(leaves: &[String]) -> BTreeSet<String> {
    leaves
        .iter()
        .filter(|leaf| !leaf.is_empty())
        .cloned()
        .collect()
}

fn wire_paths(rows: &[MailboxRow], leaves: &[String]) -> Vec<String> {
    let mut by_id = BTreeMap::new();
    for (index, row) in rows.iter().enumerate() {
        by_id.entry(row.id.as_str()).or_insert(index);
    }
    (0..rows.len())
        .map(|index| path_of(index, rows, leaves, &by_id))
        .collect()
}

fn path_of(
    start: usize,
    rows: &[MailboxRow],
    leaves: &[String],
    by_id: &BTreeMap<&str, usize>,
) -> String {
    let mut parts = Vec::new();
    let mut seen = BTreeSet::new();
    let mut current = Some(start);
    while let Some(index) = current {
        let id = rows[index].id.as_str();
        if !seen.insert(id) {
            break;
        }
        parts.push(leaves[index].as_str());
        current = rows[index]
            .parent
            .as_deref()
            .and_then(|parent| by_id.get(parent).copied());
    }
    parts.reverse();
    parts.join("/")
}

fn child_ids(rows: &[MailboxRow]) -> BTreeSet<String> {
    let known: BTreeSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
    rows.iter()
        .filter_map(|row| row.parent.as_deref())
        .filter(|parent| known.contains(parent))
        .map(str::to_string)
        .collect()
}

fn inbox_owner(rows: &[MailboxRow]) -> Option<String> {
    if let Some(row) = rows.iter().find(|row| row.role == Some(MailboxRole::Inbox)) {
        return Some(row.id.clone());
    }
    let mut named = rows.iter().filter(|row| inbox_name(&row.name));
    let first = named.next()?;
    if named.next().is_some() {
        return None;
    }
    Some(first.id.clone())
}

fn free_leaf(id: &str, used: &mut BTreeSet<String>) -> String {
    let mut leaf = preferred_leaf(id);
    while !safe_leaf(&leaf) || used.contains(&leaf) {
        leaf.push('-');
    }
    used.insert(leaf.clone());
    leaf
}

fn preferred_leaf(id: &str) -> String {
    let flat: String = id
        .bytes()
        .filter(|byte| safe_byte(*byte))
        .map(char::from)
        .collect();
    if safe_leaf(&flat) {
        return flat;
    }
    "box".to_string()
}

fn safe_byte(byte: u8) -> bool {
    (0x21..0x7f).contains(&byte) && !matches!(byte, b'/' | b'*' | b'%' | b'"' | b'\\')
}

fn safe_leaf(leaf: &str) -> bool {
    !leaf.is_empty() && !inbox_name(leaf) && leaf.bytes().all(safe_byte)
}

fn inbox_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("INBOX")
}

fn join_name(account: &str, leaf: &str, multi: bool) -> String {
    if multi {
        format!("{account}/{leaf}")
    } else {
        leaf.to_string()
    }
}

fn one<'a>(mut hits: impl Iterator<Item = &'a BoxName>) -> Option<&'a BoxName> {
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

pub(crate) fn encode_wire(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut chars = name.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            out.push_str("&-");
            continue;
        }
        if is_direct(ch) {
            out.push(ch);
            continue;
        }
        let mut run = String::new();
        run.push(ch);
        while let Some(next) = chars
            .peek()
            .copied()
            .filter(|next| *next != '&' && !is_direct(*next))
        {
            chars.next();
            run.push(next);
        }
        out.push('&');
        out.push_str(&b64_mod(&utf16_be(&run)));
        out.push('-');
    }
    out
}

pub(crate) fn mailbox_text(mailbox: &Mailbox<'_>) -> Option<String> {
    match mailbox {
        Mailbox::Inbox => Some("INBOX".to_string()),
        Mailbox::Other(other) => decode_wire(other.as_ref()),
    }
}

pub(crate) fn wildcard_text(wildcard: &ListMailbox<'_>) -> Option<String> {
    let bytes: &[u8] = match wildcard {
        ListMailbox::Token(token) => token.as_ref(),
        ListMailbox::String(text) => text.as_ref(),
    };
    decode_wire(bytes)
}

fn decode_wire(bytes: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut index = 0;
    let mut after_base64 = false;
    while index < bytes.len() {
        if bytes[index] == b'&' {
            let part = decode_amp(&bytes[index..], after_base64)?;
            out.push_str(&part.text);
            index = index.saturating_add(part.used);
            after_base64 = part.was_base64;
            continue;
        }
        if !is_direct_byte(bytes[index]) {
            return None;
        }
        out.push(char::from(bytes[index]));
        index = index.saturating_add(1);
        after_base64 = false;
    }
    Some(out)
}

struct Amp {
    text: String,
    used: usize,
    was_base64: bool,
}

fn decode_amp(bytes: &[u8], after_base64: bool) -> Option<Amp> {
    if bytes.get(1) == Some(&b'-') {
        return Some(Amp {
            text: "&".to_string(),
            used: 2,
            was_base64: false,
        });
    }
    if after_base64 {
        return None;
    }
    let end = bytes.iter().skip(1).position(|byte| *byte == b'-')?;
    let chunk = bytes.get(1..end.saturating_add(1))?;
    if chunk.is_empty() {
        return None;
    }
    let text = decode_chunk(chunk)?;
    if text.chars().any(represents_itself) {
        return None;
    }
    Some(Amp {
        text,
        used: end.saturating_add(2),
        was_base64: true,
    })
}

fn represents_itself(ch: char) -> bool {
    matches!(ch, '\u{20}'..='\u{7e}')
}

fn is_direct(ch: char) -> bool {
    u8::try_from(ch).is_ok_and(is_direct_byte)
}

fn is_direct_byte(byte: u8) -> bool {
    (0x20..=0x25).contains(&byte) || (0x27..=0x7e).contains(&byte)
}

fn utf16_be(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len().saturating_mul(2));
    for unit in text.encode_utf16() {
        bytes.extend(unit.to_be_bytes());
    }
    bytes
}

fn b64_mod(data: &[u8]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < data.len() {
        let first = u32::from(data[index]);
        let second = data.get(index + 1).copied().map_or(0, u32::from);
        let third = data.get(index + 2).copied().map_or(0, u32::from);
        let have = data.len() - index;
        let packed = (first << 16) | (second << 8) | third;
        out.push(char::from(sextet(packed >> 18)));
        out.push(char::from(sextet(packed >> 12)));
        if have > 1 {
            out.push(char::from(sextet(packed >> 6)));
        }
        if have > 2 {
            out.push(char::from(sextet(packed)));
        }
        index = index.saturating_add(3);
    }
    out
}

fn sextet(value: u32) -> u8 {
    const ALPHA: [u8; 64] = *b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+,";
    let Ok(index) = usize::try_from(value & 63) else {
        return b'A';
    };
    ALPHA.get(index).copied().unwrap_or(b'A')
}

fn b64_decode(text: &[u8]) -> Option<Vec<u8>> {
    if text.is_empty() || text.len() % 4 == 1 {
        return None;
    }
    let mut vals = Vec::with_capacity(text.len());
    for byte in text {
        vals.push(u32::from(b64_value(*byte)?));
    }
    let mut out = Vec::with_capacity(vals.len() / 4 * 3 + 2);
    let mut index = 0;
    while index < vals.len() {
        let have = vals.len() - index;
        if have == 1 {
            return None;
        }
        let v0 = vals[index];
        let v1 = vals.get(index + 1).copied().unwrap_or(0);
        let v2 = vals.get(index + 2).copied().unwrap_or(0);
        let v3 = vals.get(index + 3).copied().unwrap_or(0);
        let packed = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(low_byte(packed >> 16));
        if have > 2 {
            out.push(low_byte(packed >> 8));
        }
        if have > 3 {
            out.push(low_byte(packed));
        }
        index = index.saturating_add(4);
    }
    Some(out)
}

fn b64_value(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => byte.checked_sub(b'A'),
        b'a'..=b'z' => byte.checked_sub(b'a')?.checked_add(26),
        b'0'..=b'9' => byte.checked_sub(b'0')?.checked_add(52),
        b'+' => Some(62),
        b',' => Some(63),
        _ => None,
    }
}

fn low_byte(value: u32) -> u8 {
    u8::try_from(value & 0xff).unwrap_or(0)
}

fn decode_chunk(text: &[u8]) -> Option<String> {
    let raw = b64_decode(text)?;
    let (pairs, rest) = raw.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let mut units = Vec::with_capacity(pairs.len());
    for pair in pairs {
        units.push(u16::from_be_bytes(*pair));
    }
    let text = String::from_utf16(&units).ok()?;
    if text.is_empty() {
        return None;
    }
    Some(text)
}

pub(crate) fn wild_match(pattern: &str, name: &str) -> bool {
    match_bytes(pattern.as_bytes(), name.as_bytes())
}

fn split_leaf(name: &str) -> (&str, &str) {
    match name.rfind('/') {
        Some(at) => (&name[..=at], &name[at + 1..]),
        None => ("", name),
    }
}

fn match_bytes(pattern: &[u8], name: &[u8]) -> bool {
    let mut prev = vec![false; name.len() + 1];
    prev[0] = true;
    for byte in pattern {
        let mut cur = vec![false; name.len() + 1];
        if *byte == b'*' || *byte == b'%' {
            cur[0] = prev[0];
            for (index, name_byte) in name.iter().enumerate() {
                let take = *byte == b'*' || *name_byte != b'/';
                cur[index + 1] = prev[index + 1] || (cur[index] && take);
            }
        } else {
            for (index, name_byte) in name.iter().enumerate() {
                cur[index + 1] = prev[index] && name_byte == byte;
            }
        }
        prev = cur;
    }
    prev[name.len()]
}

#[cfg(test)]
mod tests {
    use super::{account_boxes, decode_wire, encode_wire, find, wild_match};
    use peekbox_store::{MailboxRole, MailboxRow};

    fn row(id: &str, name: &str) -> MailboxRow {
        MailboxRow {
            id: id.to_string(),
            name: name.to_string(),
            role: None,
            parent: None,
        }
    }

    fn role_inbox(id: &str, name: &str) -> MailboxRow {
        role_row(id, name, MailboxRole::Inbox)
    }

    fn role_row(id: &str, name: &str, role: MailboxRole) -> MailboxRow {
        MailboxRow {
            role: Some(role),
            ..row(id, name)
        }
    }

    fn child(id: &str, name: &str, parent: &str) -> MailboxRow {
        MailboxRow {
            parent: Some(parent.to_string()),
            ..row(id, name)
        }
    }

    #[test]
    fn the_later_id_with_the_same_leaf_gets_a_number() {
        let boxes = account_boxes("acct", vec![row("s1", "Sent"), row("s2", "Sent")], false);
        assert_eq!(boxes[0].wire, "Sent");
        assert_eq!(boxes[1].wire, "Sent (2)");
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(
            find(&boxes, "Sent (2)").map(|item| item.id.as_str()),
            Some("s2")
        );
    }

    #[test]
    fn the_smallest_id_keeps_the_leaf() {
        let boxes = account_boxes(
            "acct",
            vec![row("a", "Sent"), row("Sent", "Sent"), row("c", "Sent-")],
            false,
        );
        assert_eq!(boxes[0].wire, "Sent (2)");
        assert_eq!(boxes[1].wire, "Sent");
        assert_eq!(boxes[2].wire, "Sent-");
        assert_eq!(
            find(&boxes, "Sent (2)").map(|item| item.id.as_str()),
            Some("a")
        );
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("Sent")
        );
        assert_eq!(
            find(&boxes, "Sent-").map(|item| item.id.as_str()),
            Some("c")
        );
    }

    #[test]
    fn a_name_used_once_stays_that_name() {
        let boxes = account_boxes("acct", vec![row("s1", "Sent"), row("d1", "Drafts")], false);
        assert_eq!(boxes[0].wire, "Sent");
        assert_eq!(boxes[1].wire, "Drafts");
    }

    #[test]
    fn sent_and_lower_sent_are_different_leaves() {
        let boxes = account_boxes("acct", vec![row("a", "Sent"), row("b", "sent")], false);
        assert_eq!(boxes[0].wire, "Sent");
        assert_eq!(boxes[1].wire, "sent");
    }

    #[test]
    fn the_role_inbox_does_not_take_the_sent_leaf() {
        let boxes = account_boxes(
            "acct",
            vec![
                role_inbox("in", "Sent"),
                row("s1", "Sent"),
                row("s2", "Sent"),
            ],
            false,
        );
        assert_eq!(boxes[0].wire, "INBOX");
        assert!(boxes[0].inbox);
        assert!(boxes[0].attributes().contains(&"\\Inbox"));
        assert_eq!(boxes[1].wire, "Sent");
        assert_eq!(boxes[2].wire, "Sent (2)");
        assert_eq!(
            find(&boxes, "INBOX").map(|item| item.id.as_str()),
            Some("in")
        );
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(
            find(&boxes, "Sent (2)").map(|item| item.id.as_str()),
            Some("s2")
        );
    }

    #[test]
    fn a_mailbox_named_inbox_does_not_win_over_the_role() {
        let boxes = account_boxes(
            "acct",
            vec![row("a", "INBOX"), role_inbox("z", "Real")],
            false,
        );
        assert_eq!(boxes[0].wire, "a");
        assert!(!boxes[0].inbox);
        assert_eq!(boxes[1].wire, "INBOX");
        assert!(boxes[1].inbox);
        assert_eq!(
            find(&boxes, "INBOX").map(|item| item.id.as_str()),
            Some("z")
        );
        assert_eq!(find(&boxes, "Real").map(|item| item.id.as_str()), Some("z"));
    }

    #[test]
    fn one_mailbox_named_inbox_is_the_inbox() {
        let boxes = account_boxes("acct", vec![row("box", "Inbox")], false);
        assert_eq!(boxes[0].wire, "INBOX");
        assert!(boxes[0].inbox);
        assert_eq!(boxes[0].attributes(), vec!["\\HasNoChildren"]);
        assert_eq!(
            find(&boxes, "inbox").map(|item| item.id.as_str()),
            Some("box")
        );
    }

    #[test]
    fn two_mailboxes_named_inbox_are_not_both_inbox() {
        let boxes = account_boxes("acct", vec![row("a", "Inbox"), row("b", "INBOX")], false);
        assert!(!boxes[0].inbox);
        assert!(!boxes[1].inbox);
        assert_eq!(boxes[0].wire, "a");
        assert_eq!(boxes[1].wire, "b");
        assert_eq!(boxes[0].attributes(), vec!["\\HasNoChildren"]);
        assert_eq!(boxes[1].attributes(), vec!["\\HasNoChildren"]);
        assert!(find(&boxes, "INBOX").is_none());
    }

    #[test]
    fn duplicate_leaves_keep_the_account_prefix() {
        let boxes = account_boxes("acct", vec![row("s1", "Sent"), row("s2", "Sent")], true);
        assert_eq!(boxes[0].wire, "acct/Sent");
        assert_eq!(boxes[1].wire, "acct/Sent (2)");
        assert_eq!(
            find(&boxes, "acct/Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(
            find(&boxes, "acct/Sent (2)").map(|item| item.id.as_str()),
            Some("s2")
        );
    }

    #[test]
    fn a_non_ascii_leaf_stays_the_stored_name() {
        let boxes = account_boxes("acct", vec![row("e", "é"), row("s1", "Sent")], false);
        assert_eq!(boxes[0].wire, "é");
        assert_eq!(boxes[1].wire, "Sent");
        assert_eq!(encode_wire(&boxes[0].wire), "&AOk-");
        assert_eq!(encode_wire("Sent"), "Sent");
        assert_eq!(find(&boxes, "é").map(|item| item.id.as_str()), Some("e"));
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
    }

    #[test]
    fn modified_utf7_keeps_ascii_and_encodes_the_rest() {
        let pairs = [
            ("Sent", "Sent"),
            ("&", "&-"),
            ("é", "&AOk-"),
            ("a&b", "a&-b"),
            ("Café", "Caf&AOk-"),
            ("台北", "&U,BTFw-"),
            ("日本語", "&ZeVnLIqe-"),
            ("a&é", "a&-&AOk-"),
            ("é&", "&AOk-&-"),
        ];
        for (name, wire) in pairs {
            assert_eq!(encode_wire(name), wire, "{name}");
            assert_eq!(
                decode_wire(wire.as_bytes()).as_deref(),
                Some(name),
                "{wire}"
            );
        }
    }

    #[test]
    fn a_bad_modified_utf7_name_is_none() {
        let bad = [
            "&",
            "&AOk",
            "&AOk-&AOk-",
            "&2AA-",
            "&AA-",
            "&AEE-",
            "&ACY-",
            "é",
        ];
        for wire in bad {
            assert_eq!(decode_wire(wire.as_bytes()), None, "{wire}");
        }
        assert_eq!(decode_wire(&[0xc3, 0xa9]), None);
        assert_eq!(decode_wire(b""), Some(String::new()));
        let amps = "&".repeat(10_000);
        assert_eq!(decode_wire(amps.as_bytes()), None);
        let long = "A".repeat(10_000);
        assert_eq!(decode_wire(long.as_bytes()).as_deref(), Some(long.as_str()));
    }

    #[test]
    fn list_shows_archive_2025_and_has_children() {
        let boxes = account_boxes(
            "acct",
            vec![
                role_row("arc", "Archive", MailboxRole::Archive),
                child("y", "2025", "arc"),
            ],
            false,
        );
        assert_eq!(boxes[0].wire, "Archive");
        assert_eq!(boxes[1].wire, "Archive/2025");
        assert!(boxes[0].attributes().contains(&"\\HasChildren"));
        assert!(boxes[0].attributes().contains(&"\\Archive"));
        assert_eq!(boxes[1].attributes(), vec!["\\HasNoChildren"]);
    }

    #[test]
    fn each_role_has_its_special_use_attribute() {
        let boxes = account_boxes(
            "acct",
            vec![
                role_row("in", "Inbox", MailboxRole::Inbox),
                role_row("a", "Archive", MailboxRole::Archive),
                role_row("d", "Drafts", MailboxRole::Drafts),
                role_row("s", "Sent", MailboxRole::Sent),
                role_row("j", "Junk", MailboxRole::Junk),
                role_row("t", "Trash", MailboxRole::Trash),
            ],
            false,
        );
        assert!(boxes[0].attributes().contains(&"\\Inbox"));
        assert!(boxes[1].attributes().contains(&"\\Archive"));
        assert!(boxes[2].attributes().contains(&"\\Drafts"));
        assert!(boxes[3].attributes().contains(&"\\Sent"));
        assert!(boxes[4].attributes().contains(&"\\Junk"));
        assert!(boxes[5].attributes().contains(&"\\Trash"));
        assert_eq!(boxes[0].wire, "INBOX");
        assert!(boxes[3].attributes().contains(&"\\HasNoChildren"));
    }

    #[test]
    fn a_null_role_has_no_special_use_attribute() {
        let boxes = account_boxes("acct", vec![row("n", "Notes")], false);
        assert_eq!(boxes[0].attributes(), vec!["\\HasNoChildren"]);
    }

    #[test]
    fn list_star_returns_every_level_and_percent_returns_one() {
        let boxes = account_boxes(
            "acct",
            vec![
                row("arc", "Archive"),
                child("y", "2025", "arc"),
                child("m", "Jan", "y"),
            ],
            false,
        );
        let wires: Vec<&str> = boxes.iter().map(|item| item.wire.as_str()).collect();
        let star: Vec<&str> = wires
            .iter()
            .copied()
            .filter(|wire| wild_match("*", wire))
            .collect();
        let one: Vec<&str> = wires
            .iter()
            .copied()
            .filter(|wire| wild_match("%", wire))
            .collect();
        assert_eq!(star, vec!["Archive", "Archive/2025", "Archive/2025/Jan"]);
        assert_eq!(one, vec!["Archive"]);
        assert!(!wild_match("%", "Archive/2025"));
        assert!(wild_match("Archive/%", "Archive/2025"));
        assert!(!wild_match("Archive/%", "Archive/2025/Jan"));
        assert!(boxes[0].attributes().contains(&"\\HasChildren"));
        assert!(boxes[1].attributes().contains(&"\\HasChildren"));
        assert!(boxes[2].attributes().contains(&"\\HasNoChildren"));
    }

    #[test]
    fn a_slash_inside_one_leaf_becomes_an_underscore() {
        let boxes = account_boxes(
            "acct",
            vec![row("arc", "Archive"), child("n", "2025/26", "arc")],
            false,
        );
        assert_eq!(boxes[1].wire, "Archive/2025_26");
        assert_eq!(boxes[1].wire.matches('/').count(), 1);
        assert!(wild_match("%", "2025_26"));
        assert!(!wild_match("%", "2025/26"));
    }

    #[test]
    fn a_later_sibling_gets_a_number_in_id_order() {
        let boxes = account_boxes(
            "acct",
            vec![row("m", "Sent"), row("a", "Sent"), row("b", "Sent")],
            false,
        );
        assert_eq!(boxes[0].wire, "Sent (3)");
        assert_eq!(boxes[1].wire, "Sent");
        assert_eq!(boxes[2].wire, "Sent (2)");
        assert_eq!(find(&boxes, "Sent").map(|item| item.id.as_str()), Some("a"));
        assert_eq!(
            find(&boxes, "Sent (2)").map(|item| item.id.as_str()),
            Some("b")
        );
        assert_eq!(
            find(&boxes, "Sent (3)").map(|item| item.id.as_str()),
            Some("m")
        );
    }

    #[test]
    fn the_same_leaf_under_two_parents_stays_the_leaf() {
        let boxes = account_boxes(
            "acct",
            vec![
                row("arc", "Archive"),
                child("a", "Sent", "arc"),
                row("b", "Sent"),
            ],
            false,
        );
        assert_eq!(boxes[1].wire, "Archive/Sent");
        assert_eq!(boxes[2].wire, "Sent");
    }

    #[test]
    fn a_child_keeps_the_account_prefix() {
        let boxes = account_boxes(
            "acct",
            vec![row("arc", "Archive"), child("y", "2025", "arc")],
            true,
        );
        assert_eq!(boxes[0].wire, "acct/Archive");
        assert_eq!(boxes[1].wire, "acct/Archive/2025");
        assert!(wild_match("acct/*", "acct/Archive/2025"));
        assert!(!wild_match("acct/%", "acct/Archive/2025"));
    }

    #[test]
    fn a_child_under_eacute_encodes_the_finished_name() {
        let boxes = account_boxes("acct", vec![row("p", "é"), child("c", "2025", "p")], false);
        assert_eq!(boxes[0].wire, "é");
        assert_eq!(boxes[1].wire, "é/2025");
        assert_eq!(encode_wire(&boxes[0].wire), "&AOk-");
        assert_eq!(encode_wire(&boxes[1].wire), "&AOk-/2025");
    }

    #[test]
    fn select_inbox_finds_the_role_when_it_has_a_parent() {
        let boxes = account_boxes(
            "acct",
            vec![
                row("arc", "Archive"),
                MailboxRow {
                    id: "in".to_string(),
                    name: "Real".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: Some("arc".to_string()),
                },
                child("y", "2025", "in"),
            ],
            false,
        );
        assert_eq!(boxes[1].wire, "Archive/INBOX");
        assert_eq!(boxes[2].wire, "Archive/INBOX/2025");
        assert_eq!(
            find(&boxes, "INBOX").map(|item| item.id.as_str()),
            Some("in")
        );
        assert_eq!(
            find(&boxes, "Archive/INBOX").map(|item| item.id.as_str()),
            Some("in")
        );
        assert_eq!(
            find(&boxes, "Real").map(|item| item.id.as_str()),
            Some("in")
        );
    }

    #[test]
    fn a_missing_parent_does_not_add_a_level() {
        let boxes = account_boxes("acct", vec![child("y", "2025", "gone")], false);
        assert_eq!(boxes[0].wire, "2025");
        assert_eq!(boxes[0].attributes(), vec!["\\HasNoChildren"]);
    }

    #[test]
    fn a_parent_cycle_still_returns_a_name() {
        let boxes = account_boxes(
            "acct",
            vec![
                MailboxRow {
                    id: "a".to_string(),
                    name: "A".to_string(),
                    role: None,
                    parent: Some("b".to_string()),
                },
                MailboxRow {
                    id: "b".to_string(),
                    name: "B".to_string(),
                    role: None,
                    parent: Some("a".to_string()),
                },
            ],
            false,
        );
        assert_eq!(boxes[0].wire, "B/A");
        assert_eq!(boxes[1].wire, "A/B");
        assert!(boxes[0].attributes().contains(&"\\HasChildren"));
        assert!(boxes[1].attributes().contains(&"\\HasChildren"));
    }

    #[test]
    fn caps_advertise_special_use_without_a_session() {
        for (plain, before) in [(false, true), (false, false), (true, true), (true, false)] {
            let text = crate::caps(plain, before)
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" ");
            assert!(
                text.contains("SPECIAL-USE"),
                "plain={plain} before={before} {text}"
            );
        }
    }
}
