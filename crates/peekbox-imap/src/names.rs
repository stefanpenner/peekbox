//! Wire names for mailboxes. INBOX is one mailbox: the role, or the only name INBOX.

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
    let mut boxes = Vec::with_capacity(rows.len());
    for row in rows {
        let MailboxRow { id, name, .. } = row;
        let owns = owner.as_deref() == Some(id.as_str());
        let leaf = if owns {
            "INBOX".to_string()
        } else if inbox_name(&name) {
            free_leaf(&id, &mut used)
        } else {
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

pub(crate) fn mailbox_text(mailbox: &Mailbox<'_>) -> String {
    match mailbox {
        Mailbox::Inbox => "INBOX".to_string(),
        Mailbox::Other(other) => String::from_utf8_lossy(other.as_ref()).into_owned(),
    }
}

pub(crate) fn wildcard_text(wildcard: &ListMailbox<'_>) -> String {
    match wildcard {
        ListMailbox::Token(token) => String::from_utf8_lossy(token.as_ref()).into_owned(),
        ListMailbox::String(text) => String::from_utf8_lossy(text.as_ref()).into_owned(),
    }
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
