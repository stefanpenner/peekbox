//! SEARCH match over one snapshot.

use std::num::NonZeroU32;

use imap_codec::imap_types::datetime::NaiveDate;
use imap_codec::imap_types::search::SearchKey;
use imap_codec::imap_types::sequence::SequenceSet;

use crate::body::{body_bytes, contains_ci, header_has, internal_day, sent_day};
use crate::mail::{has_flag, Mail};
use crate::seqset::{from_sequence_set, resolve_sequence, resolve_uids};

pub(crate) fn hits(mails: &[Mail], keys: &[SearchKey<'_>], uid: bool) -> Vec<NonZeroU32> {
    mails
        .iter()
        .filter(|mail| keys.iter().all(|key| hit(mail, key, mails)))
        .filter_map(|mail| NonZeroU32::try_from(if uid { mail.uid } else { mail.seq }).ok())
        .collect()
}

fn hit(mail: &Mail, key: &SearchKey<'_>, mails: &[Mail]) -> bool {
    match key {
        SearchKey::And(keys) => keys.as_ref().iter().all(|key| hit(mail, key, mails)),
        SearchKey::All | SearchKey::Old => true,
        SearchKey::New | SearchKey::Recent => false,
        SearchKey::Not(inner) => !hit(mail, inner, mails),
        SearchKey::Or(left, right) => hit(mail, left, mails) || hit(mail, right, mails),
        SearchKey::SequenceSet(set) => in_seqs(mail.seq, set, mails.len()),
        SearchKey::Uid(set) => in_uids(mail.uid, set, mails),
        SearchKey::Answered => has_flag(&mail.flags, "\\Answered"),
        SearchKey::Deleted => has_flag(&mail.flags, "\\Deleted"),
        SearchKey::Draft => has_flag(&mail.flags, "\\Draft"),
        SearchKey::Flagged => has_flag(&mail.flags, "\\Flagged"),
        SearchKey::Seen => has_flag(&mail.flags, "\\Seen"),
        SearchKey::Unanswered => !has_flag(&mail.flags, "\\Answered"),
        SearchKey::Undeleted => !has_flag(&mail.flags, "\\Deleted"),
        SearchKey::Undraft => !has_flag(&mail.flags, "\\Draft"),
        SearchKey::Unflagged => !has_flag(&mail.flags, "\\Flagged"),
        SearchKey::Unseen => !has_flag(&mail.flags, "\\Seen"),
        SearchKey::Keyword(atom) => has_flag(&mail.flags, atom.as_ref()),
        SearchKey::Unkeyword(atom) => !has_flag(&mail.flags, atom.as_ref()),
        SearchKey::Bcc(text) => header_has(&mail.raw, b"bcc", text.as_ref()),
        SearchKey::Cc(text) => header_has(&mail.raw, b"cc", text.as_ref()),
        SearchKey::From(text) => header_has(&mail.raw, b"from", text.as_ref()),
        SearchKey::To(text) => header_has(&mail.raw, b"to", text.as_ref()),
        SearchKey::Subject(text) => header_has(&mail.raw, b"subject", text.as_ref()),
        SearchKey::Header(name, text) => header_has(&mail.raw, name.as_ref(), text.as_ref()),
        SearchKey::Body(text) => contains_ci(body_bytes(&mail.raw), text.as_ref()),
        SearchKey::Text(text) => contains_ci(&mail.raw, text.as_ref()),
        SearchKey::Larger(limit) => mail.size > u64::from(*limit),
        SearchKey::Smaller(limit) => mail.size < u64::from(*limit),
        SearchKey::Before(day) => day_cmp(internal_day(&mail.internaldate), day, Cmp::Before),
        SearchKey::On(day) => day_cmp(internal_day(&mail.internaldate), day, Cmp::On),
        SearchKey::Since(day) => day_cmp(internal_day(&mail.internaldate), day, Cmp::Since),
        SearchKey::SentBefore(day) => day_cmp(sent_day(&mail.raw), day, Cmp::Before),
        SearchKey::SentOn(day) => day_cmp(sent_day(&mail.raw), day, Cmp::On),
        SearchKey::SentSince(day) => day_cmp(sent_day(&mail.raw), day, Cmp::Since),
    }
}

#[derive(Clone, Copy)]
enum Cmp {
    Before,
    On,
    Since,
}

fn day_cmp(have: Option<chrono::NaiveDate>, want: &NaiveDate, cmp: Cmp) -> bool {
    let Some(have) = have else {
        return false;
    };
    let want = *want.as_ref();
    match cmp {
        Cmp::Before => have < want,
        Cmp::On => have == want,
        Cmp::Since => have >= want,
    }
}

fn in_seqs(seq: u32, set: &SequenceSet, len: usize) -> bool {
    let Ok(count) = u32::try_from(len) else {
        return false;
    };
    resolve_sequence(&from_sequence_set(set), count).contains(&seq)
}

fn in_uids(uid: u32, set: &SequenceSet, mails: &[Mail]) -> bool {
    let uids: Vec<u32> = mails.iter().map(|mail| mail.uid).collect();
    resolve_uids(&from_sequence_set(set), &uids).contains(&uid)
}
