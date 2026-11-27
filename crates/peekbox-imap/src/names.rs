//! Mailbox wire names.

use imap_codec::imap_types::mailbox::{ListMailbox, Mailbox};
use peekbox_store::{MailboxRole, ReadStore};

pub(crate) struct BoxName {
    pub account: String,
    pub id: String,
    pub wire: String,
    pub inbox: bool,
}

pub(crate) fn list_boxes<S: ReadStore + ?Sized>(
    store: &S,
    accounts: &[String],
) -> Result<Vec<BoxName>, ()> {
    let multi = accounts.len() > 1;
    let mut boxes = Vec::new();
    for account in accounts {
        let list = store.load_mailbox_list(account).map_err(|_| ())?;
        for row in list.rows {
            let inbox = row.role == Some(MailboxRole::Inbox);
            let leaf = if inbox { "INBOX".to_string() } else { row.name };
            let wire = if multi {
                format!("{account}/{leaf}")
            } else {
                leaf
            };
            boxes.push(BoxName {
                account: account.clone(),
                id: row.id,
                wire,
                inbox,
            });
        }
    }
    Ok(boxes)
}

pub(crate) fn find<'a>(boxes: &'a [BoxName], asked: &str) -> Option<&'a BoxName> {
    if let Some(hit) = boxes.iter().find(|item| item.wire == asked) {
        return Some(hit);
    }
    let (prefix, last) = split_leaf(asked);
    if !last.eq_ignore_ascii_case("INBOX") {
        return None;
    }
    let mut hits = boxes
        .iter()
        .filter(|item| item.inbox && split_leaf(&item.wire).0 == prefix);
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
