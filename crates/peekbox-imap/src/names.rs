//! Wire names for mailboxes. INBOX is one mailbox: the role, or the only name INBOX.
//! LIST sends a non-ASCII name as modified UTF-7. Commands decode that form.

use std::collections::BTreeSet;

use imap_codec::imap_types::mailbox::{ListMailbox, Mailbox};
use peekbox_store::{Error, MailboxRole, MailboxRow, ReadStore};

pub(crate) struct BoxName {
    pub account: String,
    pub id: String,
    pub wire: String,
    stored: String,
    pub inbox: bool,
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
    let mut used = reserved_leaves(&rows, owner.as_deref());
    let mut taken = BTreeSet::new();
    let mut boxes = Vec::with_capacity(rows.len());
    for row in rows {
        let MailboxRow { id, name, .. } = row;
        let owns = owner.as_deref() == Some(id.as_str());
        let leaf = if owns {
            "INBOX".to_string()
        } else if inbox_name(&name) || taken.contains(&name) {
            free_leaf(&id, &mut used)
        } else {
            taken.insert(name.clone());
            name.clone()
        };
        boxes.push(BoxName {
            account: account.to_string(),
            id,
            wire: join_name(account, &leaf, multi),
            stored: join_name(account, &name, multi),
            inbox: owns,
        });
    }
    boxes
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

fn reserved_leaves(rows: &[MailboxRow], owner: Option<&str>) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    if owner.is_some() {
        used.insert("INBOX".to_string());
    }
    for row in rows {
        if !inbox_name(&row.name) {
            used.insert(row.name.clone());
        }
    }
    used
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
    use super::{account_boxes, decode_wire, encode_wire, find};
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
        MailboxRow {
            id: id.to_string(),
            name: name.to_string(),
            role: Some(MailboxRole::Inbox),
            parent: None,
        }
    }

    #[test]
    fn the_second_row_with_the_same_leaf_gets_free_leaf() {
        let boxes = account_boxes("acct", vec![row("s1", "Sent"), row("s2", "Sent")], false);
        assert_eq!(boxes[0].wire, "Sent");
        assert_eq!(boxes[1].wire, "s2");
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(find(&boxes, "s2").map(|item| item.id.as_str()), Some("s2"));
    }

    #[test]
    fn a_later_row_whose_id_is_the_taken_leaf_gets_dashes() {
        let boxes = account_boxes(
            "acct",
            vec![row("a", "Sent"), row("Sent", "Sent"), row("c", "Sent-")],
            false,
        );
        assert_eq!(boxes[0].wire, "Sent");
        assert_eq!(boxes[1].wire, "Sent--");
        assert_eq!(boxes[2].wire, "Sent-");
        assert_eq!(
            find(&boxes, "Sent--").map(|item| item.id.as_str()),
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
        assert_eq!(boxes[1].wire, "Sent");
        assert_eq!(boxes[2].wire, "s2");
        assert_eq!(
            find(&boxes, "INBOX").map(|item| item.id.as_str()),
            Some("in")
        );
        assert_eq!(
            find(&boxes, "Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(find(&boxes, "s2").map(|item| item.id.as_str()), Some("s2"));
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
        assert!(find(&boxes, "INBOX").is_none());
    }

    #[test]
    fn duplicate_leaves_keep_the_account_prefix() {
        let boxes = account_boxes("acct", vec![row("s1", "Sent"), row("s2", "Sent")], true);
        assert_eq!(boxes[0].wire, "acct/Sent");
        assert_eq!(boxes[1].wire, "acct/s2");
        assert_eq!(
            find(&boxes, "acct/Sent").map(|item| item.id.as_str()),
            Some("s1")
        );
        assert_eq!(
            find(&boxes, "acct/s2").map(|item| item.id.as_str()),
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
}
