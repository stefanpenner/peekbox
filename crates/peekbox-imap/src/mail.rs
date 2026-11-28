//! One mailbox snapshot for a command.

use std::collections::BTreeSet;

use peekbox_store::view::VisibleView;
use peekbox_store::{read_mailbox, Entry, Error, ReadStore};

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
    let mut mails = Vec::with_capacity(view.entries.len());
    for (index, entry) in view.entries.iter().enumerate() {
        mails.push(mail_from(store, index, entry, read_blobs)?);
    }
    Ok(mails)
}

pub(crate) fn has_flag(flags: &[String], name: &str) -> bool {
    flags.iter().any(|flag| {
        flag.eq_ignore_ascii_case(name)
            || flag
                .trim_start_matches('\\')
                .eq_ignore_ascii_case(name.trim_start_matches('\\'))
    })
}

pub(crate) fn count_u32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

fn mail_from<S: ReadStore + ?Sized>(
    store: &S,
    index: usize,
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
    let seq = count_u32(index)
        .checked_add(1)
        .ok_or_else(|| Error::invalid("seq"))?;
    Ok(Mail {
        seq,
        uid: entry.uid,
        flags: entry.flags.clone(),
        internaldate: entry.internaldate.clone(),
        size: entry.size,
        raw,
    })
}
