//! SEARCH match over one snapshot.

use std::num::NonZeroU32;

use imap_codec::imap_types::datetime::NaiveDate;
use imap_codec::imap_types::search::SearchKey;
use imap_codec::imap_types::sequence::SequenceSet;

use crate::body::{body_bytes, contains_ci, header_has, internal_day, sent_day};
use crate::mail::{has_flag, Mail};
use crate::seqset::{from_sequence_set, resolve_sequence, resolve_uids};

pub(crate) fn hits(mails: &[Mail], keys: &[SearchKey<'_>], uid: bool) -> Vec<NonZeroU32> {
    let picked = resolve_sets(keys, mails);

    mails
        .iter()
        .filter(|mail| keys.iter().all(|key| hit(mail, key, &picked)))
        .filter_map(|mail| NonZeroU32::try_from(if uid { mail.uid } else { mail.seq }).ok())
        .collect()
}

fn hit(mail: &Mail, key: &SearchKey<'_>, picked: &Sets<'_>) -> bool {
    match key {
        SearchKey::And(keys) => keys.as_ref().iter().all(|key| hit(mail, key, picked)),
        SearchKey::All | SearchKey::Old => true,
        SearchKey::New | SearchKey::Recent => false,
        SearchKey::Not(inner) => !hit(mail, inner, picked),
        SearchKey::Or(left, right) => hit(mail, left, picked) || hit(mail, right, picked),
        SearchKey::SequenceSet(set) => set_has(&picked.seqs, set, mail.seq),
        SearchKey::Uid(set) => set_has(&picked.uids, set, mail.uid),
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

struct Sets<'a> {
    seqs: Vec<(&'a SequenceSet, Vec<u32>)>,
    uids: Vec<(&'a SequenceSet, Vec<u32>)>,
}

fn resolve_sets<'a>(keys: &'a [SearchKey<'_>], mails: &[Mail]) -> Sets<'a> {
    let mut picked = Sets {
        seqs: Vec::new(),
        uids: Vec::new(),
    };
    let mut mailbox_uids = None;
    for key in keys {
        collect(key, mails, &mut picked, &mut mailbox_uids);
    }
    picked
}

fn collect<'a>(
    node: &'a SearchKey<'_>,
    mails: &[Mail],
    picked: &mut Sets<'a>,
    mailbox_uids: &mut Option<Vec<u32>>,
) {
    match node {
        SearchKey::And(keys) => {
            for key in keys.as_ref() {
                collect(key, mails, picked, mailbox_uids);
            }
        }
        SearchKey::Not(inner) => collect(inner, mails, picked, mailbox_uids),
        SearchKey::Or(left, right) => {
            collect(left, mails, picked, mailbox_uids);
            collect(right, mails, picked, mailbox_uids);
        }
        SearchKey::SequenceSet(set) => picked.seqs.push((set, seq_numbers(set, mails.len()))),
        SearchKey::Uid(set) => {
            let uids =
                mailbox_uids.get_or_insert_with(|| mails.iter().map(|mail| mail.uid).collect());
            picked
                .uids
                .push((set, resolve_uids(&from_sequence_set(set), uids)));
        }
        SearchKey::All
        | SearchKey::Answered
        | SearchKey::Bcc(_)
        | SearchKey::Before(_)
        | SearchKey::Body(_)
        | SearchKey::Cc(_)
        | SearchKey::Deleted
        | SearchKey::Draft
        | SearchKey::Flagged
        | SearchKey::From(_)
        | SearchKey::Header(_, _)
        | SearchKey::Keyword(_)
        | SearchKey::Larger(_)
        | SearchKey::New
        | SearchKey::Old
        | SearchKey::On(_)
        | SearchKey::Recent
        | SearchKey::Seen
        | SearchKey::SentBefore(_)
        | SearchKey::SentOn(_)
        | SearchKey::SentSince(_)
        | SearchKey::Since(_)
        | SearchKey::Smaller(_)
        | SearchKey::Subject(_)
        | SearchKey::Text(_)
        | SearchKey::To(_)
        | SearchKey::Unanswered
        | SearchKey::Undeleted
        | SearchKey::Undraft
        | SearchKey::Unflagged
        | SearchKey::Unkeyword(_)
        | SearchKey::Unseen => {}
    }
}

fn seq_numbers(set: &SequenceSet, len: usize) -> Vec<u32> {
    let Ok(count) = u32::try_from(len) else {
        return Vec::new();
    };
    resolve_sequence(&from_sequence_set(set), count)
}

fn set_has(rows: &[(&SequenceSet, Vec<u32>)], set: &SequenceSet, id: u32) -> bool {
    rows.iter()
        .find(|(key, _)| *key == set)
        .is_some_and(|(_, ids)| ids.binary_search(&id).is_ok())
}

#[cfg(test)]
mod tests {
    use imap_codec::imap_types::core::{Atom, Vec1};
    use imap_codec::imap_types::search::SearchKey;
    use imap_codec::imap_types::sequence::SequenceSet;

    use super::hits;
    use crate::mail::Mail;

    fn mail(seq: u32, uid: u32, flags: &[&str]) -> Mail {
        Mail {
            seq,
            uid,
            flags: flags.iter().map(ToString::to_string).collect(),
            internaldate: String::new(),
            size: 0,
            raw: Vec::new(),
        }
    }

    fn set(text: &str) -> SequenceSet {
        SequenceSet::try_from(text).expect("set")
    }

    fn ids(mails: &[Mail], keys: &[SearchKey<'_>], uid: bool) -> Vec<u32> {
        hits(mails, keys, uid).into_iter().map(u32::from).collect()
    }

    fn sample() -> Vec<Mail> {
        vec![
            mail(1, 10, &[r"\Seen"]),
            mail(2, 2, &["Seen"]),
            mail(3, 7, &[]),
        ]
    }

    #[test]
    fn sequence_and_uid_sets_keep_the_same_hits() {
        let mails = sample();
        assert_eq!(ids(&mails, &[SearchKey::SequenceSet(set("2"))], false), [2]);
        assert_eq!(ids(&mails, &[SearchKey::SequenceSet(set("*"))], false), [3]);
        assert_eq!(
            ids(&mails, &[SearchKey::SequenceSet(set("1:*"))], false),
            [1, 2, 3]
        );
        assert_eq!(
            ids(&mails, &[SearchKey::SequenceSet(set("3:1"))], false),
            [1, 2, 3]
        );
        assert!(ids(&mails, &[SearchKey::SequenceSet(set("4"))], false).is_empty());
        assert_eq!(ids(&mails, &[SearchKey::Uid(set("10"))], false), [1]);
        assert_eq!(ids(&mails, &[SearchKey::Uid(set("*"))], false), [3]);
        assert_eq!(ids(&mails, &[SearchKey::Uid(set("2:*"))], false), [2, 3]);
        assert_eq!(ids(&mails, &[SearchKey::Uid(set("2:*"))], true), [2, 7]);
        assert_eq!(ids(&mails, &[SearchKey::SequenceSet(set("1"))], true), [10]);
        let or = SearchKey::Or(
            Box::new(SearchKey::SequenceSet(set("1"))),
            Box::new(SearchKey::Uid(set("7"))),
        );
        assert_eq!(ids(&mails, &[or], false), [1, 3]);
        let not_span = SearchKey::Not(Box::new(SearchKey::SequenceSet(set("1:2"))));
        let or_not = SearchKey::Or(Box::new(not_span), Box::new(SearchKey::Uid(set("2"))));
        assert_eq!(ids(&mails, &[or_not], false), [2, 3]);
        let both = SearchKey::And(
            Vec1::try_from(vec![
                SearchKey::SequenceSet(set("1:3")),
                SearchKey::SequenceSet(set("2")),
            ])
            .expect("and"),
        );
        assert_eq!(ids(&mails, &[both], false), [2]);
        let seen_span = SearchKey::And(
            Vec1::try_from(vec![SearchKey::Seen, SearchKey::SequenceSet(set("1:2"))]).expect("and"),
        );
        assert_eq!(ids(&mails, &[seen_span], false), [1]);
        let nested = SearchKey::And(
            Vec1::try_from(vec![
                SearchKey::Or(
                    Box::new(SearchKey::SequenceSet(set("1"))),
                    Box::new(SearchKey::SequenceSet(set("3"))),
                ),
                SearchKey::Uid(set("10")),
            ])
            .expect("and"),
        );
        assert_eq!(ids(&mails, &[nested], false), [1]);
        assert!(ids(&[], &[SearchKey::SequenceSet(set("*"))], false).is_empty());
        assert!(ids(&[], &[SearchKey::Uid(set("*"))], true).is_empty());
    }

    #[test]
    fn seen_matches_the_system_flag_not_the_keyword() {
        let mails = sample();
        let keyword = Atom::try_from("Seen").expect("atom");
        assert_eq!(ids(&mails, &[SearchKey::Seen], false), [1]);
        assert_eq!(ids(&mails, &[SearchKey::Keyword(keyword)], false), [2]);
        assert_eq!(ids(&mails, &[SearchKey::Unseen], false), [2, 3]);
    }
}
