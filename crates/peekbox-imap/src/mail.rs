//! One mailbox snapshot for a command.

use std::collections::BTreeSet;

use peekbox_store::view::VisibleView;
use peekbox_store::{read_mailbox, Entry, Error, ReadStore};

use crate::seqset::{resolve_sequence, resolve_uids, SeqRange};

pub(crate) struct Mail {
    pub seq: u32,
    pub uid: u32,
    pub flags: Vec<String>,
    pub internaldate: String,
    pub size: u64,
    pub raw: Vec<u8>,
}

pub(crate) fn load_view<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
) -> Result<VisibleView, Error> {
    read_mailbox(store, account, mailbox, pin)
}

pub(crate) fn load_mails<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
    read_blobs: bool,
) -> Result<Vec<Mail>, Error> {
    let view = load_view(store, account, mailbox, pin)?;
    collect_mails(store, &view, read_blobs, None)
}

pub(crate) fn load_mails_in_set<S: ReadStore + ?Sized>(
    store: &S,
    account: &str,
    mailbox: &str,
    pin: Option<&BTreeSet<String>>,
    read_blobs: bool,
    ranges: &[SeqRange],
    uid: bool,
) -> Result<Vec<Mail>, Error> {
    let view = load_view(store, account, mailbox, pin)?;
    let picked = blob_seqs(&view, read_blobs, ranges, uid)?;
    collect_mails(store, &view, read_blobs, Some(&picked))
}

pub(crate) fn has_flag(flags: &[String], name: &str) -> bool {
    flags.iter().any(|flag| flag.eq_ignore_ascii_case(name))
}

pub(crate) fn count_u32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn collect_mails<S: ReadStore + ?Sized>(
    store: &S,
    view: &VisibleView,
    read_blobs: bool,
    only: Option<&BTreeSet<u32>>,
) -> Result<Vec<Mail>, Error> {
    let mut mails = Vec::with_capacity(view.entries.len());
    for (index, entry) in view.entries.iter().enumerate() {
        let seq = seq_of(index)?;
        let read = read_blobs && only.is_none_or(|seqs| seqs.contains(&seq));
        mails.push(mail_from(store, seq, entry, read)?);
    }
    Ok(mails)
}

fn blob_seqs(
    view: &VisibleView,
    read_blobs: bool,
    ranges: &[SeqRange],
    uid: bool,
) -> Result<BTreeSet<u32>, Error> {
    if !read_blobs {
        return Ok(BTreeSet::new());
    }
    if uid {
        return uid_seqs(view, ranges);
    }
    let Ok(count) = u32::try_from(view.entries.len()) else {
        return Ok(BTreeSet::new());
    };
    Ok(resolve_sequence(ranges, count).into_iter().collect())
}

fn uid_seqs(view: &VisibleView, ranges: &[SeqRange]) -> Result<BTreeSet<u32>, Error> {
    let uids: Vec<u32> = view.entries.iter().map(|entry| entry.uid).collect();
    let picked = resolve_uids(ranges, &uids);
    let mut seqs = BTreeSet::new();
    for (index, entry) in view.entries.iter().enumerate() {
        if picked.binary_search(&entry.uid).is_ok() {
            seqs.insert(seq_of(index)?);
        }
    }
    Ok(seqs)
}

fn seq_of(index: usize) -> Result<u32, Error> {
    count_u32(index)
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq"))
}

fn mail_from<S: ReadStore + ?Sized>(
    store: &S,
    seq: u32,
    entry: &Entry,
    read_blobs: bool,
) -> Result<Mail, Error> {
    let raw = if read_blobs {
        let Some(raw) = store.get_blob(&entry.blob)? else {
            return Err(Error::missing("blob"));
        };
        raw
    } else {
        Vec::new()
    };
    Ok(Mail {
        seq,
        uid: entry.uid,
        flags: entry.flags.clone(),
        internaldate: entry.internaldate.clone(),
        size: entry.size,
        raw,
    })
}

#[cfg(test)]
mod tests {
    use super::has_flag;

    #[test]
    fn has_flag_keeps_a_keyword_apart_from_a_system_flag() {
        let system = vec!["\\Seen".to_string()];
        let keyword = vec!["Seen".to_string()];
        assert!(has_flag(&system, "\\Seen"));
        assert!(has_flag(&system, "\\seen"));
        assert!(!has_flag(&system, "Seen"));
        assert!(has_flag(&keyword, "Seen"));
        assert!(has_flag(&keyword, "seen"));
        assert!(!has_flag(&keyword, "\\Seen"));
    }
}
