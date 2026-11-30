//! FETCH items for one message.

use std::borrow::Cow;
use std::num::NonZeroU32;

use imap_codec::imap_types::core::NString;
use imap_codec::imap_types::fetch::{
    MacroOrMessageDataItemNames, MessageDataItem, MessageDataItemName, Section,
};
use imap_codec::imap_types::flag::{Flag, FlagFetch};
use imap_codec::imap_types::response::Data;
use imap_codec::imap_types::sequence::SequenceSet;

use crate::body::{
    envelope, internal_date, nstring, nstring_vec, owned_section, section_bytes, structure,
};
use crate::mail::Mail;
use crate::section::slice_partial;
use crate::seqset::{from_sequence_set, resolve_sequence, resolve_uids};
use crate::wire;

/// A FETCH that cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FetchFail {
    /// The tagged reply stays `BAD command unknown`.
    Bad,
    /// Present bytes contain a NUL. The tagged reply is `NO store`.
    Nul,
}

pub(crate) fn fetch_lines(
    mails: &[Mail],
    set: &SequenceSet,
    spec: &MacroOrMessageDataItemNames<'_>,
    uid: bool,
) -> Result<Vec<u8>, FetchFail> {
    let names = item_names(spec, uid);
    if names.iter().any(is_binary) {
        return Err(FetchFail::Bad);
    }
    let mut out = Vec::new();
    for index in indexes(set, mails, uid) {
        append_fetch(&mut out, &mails[index], &names)?;
    }
    Ok(out)
}

fn append_fetch(
    out: &mut Vec<u8>,
    mail: &Mail,
    names: &[MessageDataItemName<'_>],
) -> Result<(), FetchFail> {
    let mut items = Vec::new();
    for name in names {
        if let Some(item) = one_item(mail, name)? {
            items.push(item);
        }
    }
    let data = Data::fetch(mail.seq, items).map_err(|_| FetchFail::Nul)?;
    out.extend(wire::data_line(data));
    Ok(())
}

fn one_item<'a>(
    mail: &'a Mail,
    name: &MessageDataItemName<'a>,
) -> Result<Option<MessageDataItem<'a>>, FetchFail> {
    let item = match name {
        MessageDataItemName::Body => {
            MessageDataItem::Body(structure(&mail.raw).ok_or(FetchFail::Bad)?)
        }
        MessageDataItemName::BodyStructure => {
            MessageDataItem::BodyStructure(structure(&mail.raw).ok_or(FetchFail::Bad)?)
        }
        MessageDataItemName::Envelope => {
            MessageDataItem::Envelope(envelope(&mail.raw).map_err(|_| FetchFail::Nul)?)
        }
        MessageDataItemName::Flags => MessageDataItem::Flags(flag_list(&mail.flags)),
        MessageDataItemName::InternalDate => {
            let Some(date) = internal_date(&mail.internaldate) else {
                return Err(FetchFail::Nul);
            };
            MessageDataItem::InternalDate(date)
        }
        MessageDataItemName::Rfc822 => {
            reject_nul(&mail.raw)?;
            MessageDataItem::Rfc822(nstring(&mail.raw))
        }
        MessageDataItemName::Rfc822Header => {
            MessageDataItem::Rfc822Header(header_nstring(&mail.raw)?)
        }
        MessageDataItemName::Rfc822Size => {
            MessageDataItem::Rfc822Size(u32::try_from(mail.size).unwrap_or(u32::MAX))
        }
        MessageDataItemName::Rfc822Text => {
            let text = crate::body::body_bytes(&mail.raw);
            reject_nul(text)?;
            MessageDataItem::Rfc822Text(nstring(text))
        }
        MessageDataItemName::Uid => {
            MessageDataItem::Uid(NonZeroU32::try_from(mail.uid).map_err(|_| FetchFail::Bad)?)
        }
        MessageDataItemName::BodyExt {
            section, partial, ..
        } => body_ext(mail, section.as_ref(), *partial)?,
        MessageDataItemName::Binary { .. } | MessageDataItemName::BinarySize { .. } => {
            return Err(FetchFail::Bad);
        }
    };
    Ok(Some(item))
}

fn body_ext<'a>(
    mail: &'a Mail,
    section: Option<&Section<'a>>,
    partial: Option<(u32, NonZeroU32)>,
) -> Result<MessageDataItem<'a>, FetchFail> {
    let origin = partial.map(|(start, _)| start);
    let data = section_nstring(&mail.raw, section, partial)?;
    Ok(MessageDataItem::BodyExt {
        section: section.cloned(),
        origin,
        data,
    })
}

fn section_nstring<'a>(
    raw: &'a [u8],
    section: Option<&Section<'_>>,
    partial: Option<(u32, NonZeroU32)>,
) -> Result<NString<'a>, FetchFail> {
    let Some(bytes) = section_bytes(raw, section) else {
        return Ok(NString::NIL);
    };
    match bytes {
        Cow::Borrowed(bytes) => checked_nstring(partial_slice(bytes, partial)),
        Cow::Owned(bytes) => {
            let slice = partial_slice(&bytes, partial);
            reject_nul(slice)?;
            Ok(nstring_vec(slice.to_vec()))
        }
    }
}

fn checked_nstring(bytes: &[u8]) -> Result<NString<'_>, FetchFail> {
    reject_nul(bytes)?;
    Ok(nstring(bytes))
}

fn reject_nul(bytes: &[u8]) -> Result<(), FetchFail> {
    if bytes.contains(&0) {
        Err(FetchFail::Nul)
    } else {
        Ok(())
    }
}

fn partial_slice(bytes: &[u8], partial: Option<(u32, NonZeroU32)>) -> &[u8] {
    let Some((start, count)) = partial else {
        return bytes;
    };
    let start = usize::try_from(start).unwrap_or(usize::MAX);
    let count = usize::try_from(count.get()).unwrap_or(usize::MAX);
    slice_partial(bytes, start, Some(count))
}

fn flag_list(flags: &[String]) -> Vec<FlagFetch<'_>> {
    flags
        .iter()
        .filter_map(|flag| Flag::try_from(flag.as_str()).ok().map(FlagFetch::Flag))
        .collect()
}

fn header_nstring(raw: &[u8]) -> Result<NString<'static>, FetchFail> {
    let bytes = owned_section(raw, Some(&Section::Header(None)));
    reject_nul(&bytes)?;
    Ok(nstring_vec(bytes))
}

fn item_names<'a>(
    spec: &'a MacroOrMessageDataItemNames<'a>,
    uid: bool,
) -> Vec<MessageDataItemName<'a>> {
    let mut names = match spec {
        MacroOrMessageDataItemNames::Macro(mac) => mac.expand(),
        MacroOrMessageDataItemNames::MessageDataItemNames(items) => items.clone(),
    };
    if uid
        && !names
            .iter()
            .any(|name| matches!(name, MessageDataItemName::Uid))
    {
        names.push(MessageDataItemName::Uid);
    }
    names
}

fn is_binary(name: &MessageDataItemName<'_>) -> bool {
    matches!(
        name,
        MessageDataItemName::Binary { .. } | MessageDataItemName::BinarySize { .. }
    )
}

fn indexes(set: &SequenceSet, mails: &[Mail], uid: bool) -> Vec<usize> {
    let ranges = from_sequence_set(set);
    if uid {
        let uids: Vec<u32> = mails.iter().map(|mail| mail.uid).collect();
        let picked = resolve_uids(&ranges, &uids);
        return mails
            .iter()
            .enumerate()
            .filter(|(_, mail)| picked.binary_search(&mail.uid).is_ok())
            .map(|(index, _)| index)
            .collect();
    }
    let Ok(count) = u32::try_from(mails.len()) else {
        return Vec::new();
    };
    let seqs = resolve_sequence(&ranges, count);
    seqs.into_iter()
        .filter_map(|seq| usize::try_from(seq).ok()?.checked_sub(1))
        .filter(|index| *index < mails.len())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use imap_codec::imap_types::core::Vec1;
    use imap_codec::imap_types::fetch::{
        MacroOrMessageDataItemNames, MessageDataItemName, Part, Section,
    };
    use imap_codec::imap_types::sequence::SequenceSet;

    use super::{fetch_lines, FetchFail};
    use crate::mail::Mail;

    fn part(n: u32) -> Part {
        Part(Vec1::from(NonZeroU32::new(n).expect("part")))
    }

    fn fetch_body(raw: &[u8], section: Section<'static>) -> String {
        let mail = Mail {
            seq: 1,
            uid: 1,
            flags: Vec::new(),
            internaldate: "2020-01-01T00:00:00Z".to_string(),
            size: u64::try_from(raw.len()).unwrap_or(0),
            raw: raw.to_vec(),
        };
        let spec =
            MacroOrMessageDataItemNames::MessageDataItemNames(vec![MessageDataItemName::BodyExt {
                section: Some(section),
                partial: None,
                peek: true,
            }]);
        let set = SequenceSet::try_from("1").expect("set");
        let bytes = fetch_lines(std::slice::from_ref(&mail), &set, &spec, false).expect("fetch");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn fetch_all(raw: &[u8]) -> Vec<u8> {
        let mail = Mail {
            seq: 1,
            uid: 1,
            flags: Vec::new(),
            internaldate: "2020-01-01T00:00:00Z".to_string(),
            size: u64::try_from(raw.len()).unwrap_or(0),
            raw: raw.to_vec(),
        };
        let spec =
            MacroOrMessageDataItemNames::MessageDataItemNames(vec![MessageDataItemName::BodyExt {
                section: None,
                partial: None,
                peek: true,
            }]);
        let set = SequenceSet::try_from("1").expect("set");
        fetch_lines(std::slice::from_ref(&mail), &set, &spec, false).expect("fetch")
    }

    fn one_item_lines(
        raw: &[u8],
        name: MessageDataItemName<'static>,
    ) -> Result<Vec<u8>, FetchFail> {
        let mail = Mail {
            seq: 1,
            uid: 1,
            flags: Vec::new(),
            internaldate: "2020-01-01T00:00:00Z".to_string(),
            size: u64::try_from(raw.len()).unwrap_or(0),
            raw: raw.to_vec(),
        };
        let spec = MacroOrMessageDataItemNames::MessageDataItemNames(vec![name]);
        let set = SequenceSet::try_from("1").expect("set");
        fetch_lines(std::slice::from_ref(&mail), &set, &spec, false)
    }

    fn nul_probe() -> Vec<u8> {
        let mut raw = b"Subject: hi\r\n\r\nHi".to_vec();
        raw.push(0);
        raw.extend_from_slice(b"there");
        raw
    }

    #[test]
    fn a_present_nul_is_a_store_error_and_binary_stays_bad() {
        let raw = nul_probe();
        let body = MessageDataItemName::BodyExt {
            section: None,
            partial: None,
            peek: true,
        };
        let text = MessageDataItemName::BodyExt {
            section: Some(Section::Text(None)),
            partial: None,
            peek: true,
        };
        assert_eq!(one_item_lines(&raw, body), Err(FetchFail::Nul));
        assert_eq!(one_item_lines(&raw, text), Err(FetchFail::Nul));
        assert_eq!(
            one_item_lines(&raw, MessageDataItemName::Rfc822),
            Err(FetchFail::Nul)
        );
        assert_eq!(
            one_item_lines(&raw, MessageDataItemName::Rfc822Text),
            Err(FetchFail::Nul)
        );
        let header = one_item_lines(
            &raw,
            MessageDataItemName::BodyExt {
                section: Some(Section::Header(None)),
                partial: None,
                peek: true,
            },
        )
        .expect("header");
        let header_text = String::from_utf8_lossy(&header);
        assert!(header_text.contains("Subject: hi"), "{header_text}");
        assert!(!header_text.contains("NIL"), "{header_text}");
        assert_eq!(
            one_item_lines(
                b"Subject: hi\r\n\r\nHi\r\n",
                MessageDataItemName::Binary {
                    section: Vec::new(),
                    partial: None,
                    peek: false,
                },
            ),
            Err(FetchFail::Bad)
        );
    }

    #[test]
    fn an_8bit_byte_returns_the_body() {
        let raw = b"Subject: hi\r\n\r\nHi\xffthere";
        let bytes = fetch_all(raw);
        assert!(
            bytes
                .windows(raw.len())
                .any(|window| window == raw.as_slice()),
            "{bytes:?}"
        );
        assert!(!bytes.windows(3).any(|window| window == b"NIL"));
    }

    #[test]
    fn a_missing_part_is_nil_and_an_empty_body_is_empty() {
        let raw = b"Subject: hi\r\n\r\n";
        let missing = fetch_body(raw, Section::Part(part(2)));
        assert!(missing.contains("BODY[2] NIL"), "{missing}");
        assert!(!missing.contains("BODY[2] \"\""), "{missing}");
        let empty = fetch_body(raw, Section::Text(None));
        assert!(empty.contains("BODY[TEXT] \"\""), "{empty}");
        assert!(!empty.contains("NIL"), "{empty}");
        let header = fetch_body(raw, Section::Header(None));
        assert!(header.contains("Subject: hi"), "{header}");
        assert!(!header.contains("NIL"), "{header}");
    }

    #[test]
    fn a_present_part_mime_is_the_content_header() {
        let raw = b"Content-Type: text/plain\r\nSubject: hi\r\n\r\n";
        let mime = fetch_body(raw, Section::Mime(part(1)));
        assert!(!mime.contains("BODY[1.MIME] NIL"), "{mime}");
        assert!(mime.contains("Content-Type: text/plain"), "{mime}");
        assert!(!mime.contains("Subject"), "{mime}");
        let bare = fetch_body(b"Subject: hi\r\n\r\n", Section::Mime(part(1)));
        assert!(bare.contains("BODY[1.MIME] \"\""), "{bare}");
        assert!(!bare.contains("BODY[1.MIME] NIL"), "{bare}");
        let missing = fetch_body(raw, Section::Mime(part(2)));
        assert!(missing.contains("BODY[2.MIME] NIL"), "{missing}");
    }

    fn push_text(session: &mut crate::Session<peekbox_store::MemoryStore>, text: &str) -> String {
        String::from_utf8(session.push(text.as_bytes())).expect("utf8")
    }

    fn store_with(body: Vec<u8>, internaldate: &str) -> peekbox_store::MemoryStore {
        use peekbox_store::{CommitStore, JmapState, MailIn, MailboxRole, MailboxRow, MemoryStore};
        let store = MemoryStore::new("");
        store
            .set_policy(peekbox_store::Policy::standard())
            .expect("policy");
        let list_state = JmapState::new("s0", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox_list(
                "acct",
                &[MailboxRow {
                    id: "inbox".to_string(),
                    name: "Inbox".to_string(),
                    role: Some(MailboxRole::Inbox),
                    parent: None,
                }],
                &list_state,
            )
            .expect("list");
        let mail_state = JmapState::new("s1", "m", "c", "a").expect("state");
        let _ = store
            .commit_mailbox(
                "acct",
                "inbox",
                &[MailIn {
                    jmap_id: "A".to_string(),
                    flags: Vec::new(),
                    internaldate: internaldate.to_string(),
                    body,
                }],
                &mail_state,
            )
            .expect("mail");
        store
    }

    fn subject_nul() -> Vec<u8> {
        let mut raw =
            b"Date: Tue, 1 Jan 2020 00:00:00 +0000\r\nFrom: Ada <ada@example.com>\r\nSubject: hi"
                .to_vec();
        raw.push(0);
        raw.extend_from_slice(b"there\r\n\r\n");
        raw
    }

    #[test]
    fn a_present_subject_nul_is_no_store() {
        let mut imap = crate::Session::authenticated(
            store_with(subject_nul(), "2020-01-01T00:00:00Z"),
            vec!["acct".to_string()],
        );
        let selected = push_text(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("[READ-ONLY]"), "{selected}");
        let reply = push_text(&mut imap, "A2 FETCH 1 ENVELOPE\r\n");
        assert!(reply.contains("A2 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("NIL"), "{reply}");
        assert!(!reply.contains("OK"), "{reply}");
    }

    #[test]
    fn an_envelope_without_a_nul_returns_the_subject() {
        let raw = b"Date: Tue, 1 Jan 2020 00:00:00 +0000\r\nFrom: Ada <ada@example.com>\r\nSubject: hi\r\n\r\n";
        let bytes = one_item_lines(raw, MessageDataItemName::Envelope).expect("envelope");
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("hi"), "{text}");
        assert!(text.contains("Ada"), "{text}");
        assert!(!text.contains('\0'), "{text}");
    }

    #[test]
    fn a_bad_internal_date_is_no_store() {
        let mut imap = crate::Session::authenticated(
            store_with(b"Subject: hi\r\n\r\n".to_vec(), "2026-13-01T00:00:00Z"),
            vec!["acct".to_string()],
        );
        let selected = push_text(&mut imap, "A1 SELECT INBOX\r\n");
        assert!(selected.contains("EXISTS"), "{selected}");
        let reply = push_text(&mut imap, "A2 FETCH 1 INTERNALDATE\r\n");
        assert!(reply.contains("A2 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("OK"), "{reply}");
        assert!(!reply.contains("FETCH"), "{reply}");
        let uid = push_text(&mut imap, "A3 UID FETCH 1:* INTERNALDATE\r\n");
        assert!(uid.contains("A3 NO"), "{uid}");
        assert!(uid.contains("store"), "{uid}");
        assert!(!uid.contains("OK"), "{uid}");
        assert!(!uid.contains("FETCH"), "{uid}");
    }
}
