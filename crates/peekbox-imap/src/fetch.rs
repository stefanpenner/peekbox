//! FETCH items for one message.

use std::borrow::Cow;
use std::num::NonZeroU32;

use imap_codec::imap_types::core::{LiteralMode, NString, NString8, Vec1};
use imap_codec::imap_types::extensions::binary::Literal8;
use imap_codec::imap_types::fetch::{
    MacroOrMessageDataItemNames, MessageDataItem, MessageDataItemName, Part, Section,
};
use imap_codec::imap_types::flag::{Flag, FlagFetch};
use imap_codec::imap_types::response::Data;
use imap_codec::imap_types::sequence::SequenceSet;

use crate::body::{
    envelope, internal_date, mask_nul, nstring, nstring_vec, owned_section, section_bytes,
    structure,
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
    /// This message is omitted. Other messages in the range stay.
    /// The tagged reply is `NO store`.
    Nul,
    /// This item is omitted. Other items of the message stay.
    /// The tagged reply is `NO store`.
    Item,
}

/// Untagged FETCH lines, plus whether one message still needs `NO store`.
pub(crate) struct FetchLines {
    /// Lines for the messages that could be written.
    pub(crate) bytes: Vec<u8>,
    /// True when one item or one message returns `NO store`.
    pub(crate) store: bool,
}

pub(crate) fn fetch_lines(
    mails: &[Mail],
    set: &SequenceSet,
    spec: &MacroOrMessageDataItemNames<'_>,
    uid: bool,
) -> Result<FetchLines, FetchFail> {
    let names = item_names(spec, uid);
    let mut bytes = Vec::new();
    let mut store = false;
    for index in indexes(set, mails, uid) {
        if append_fetch(&mut bytes, &mails[index], &names)? {
            store = true;
        }
    }
    Ok(FetchLines { bytes, store })
}

fn append_fetch(
    out: &mut Vec<u8>,
    mail: &Mail,
    names: &[MessageDataItemName<'_>],
) -> Result<bool, FetchFail> {
    let mut items = Vec::new();
    let mut nil_sizes: Vec<(usize, Vec<NonZeroU32>)> = Vec::new();
    let mut store = false;
    for name in names {
        if let MessageDataItemName::BinarySize { section } = name {
            if binary_bytes(&mail.raw, section).is_none() {
                // The codec size is a number. A missing section is NIL, same as BINARY.
                nil_sizes.push((items.len(), section.to_vec()));
                continue;
            }
        }
        match one_item(mail, name) {
            Ok(item) => items.push(item),
            Err(FetchFail::Item) => store = true,
            Err(FetchFail::Nul) => return Ok(true),
            Err(err) => return Err(err),
        }
    }
    if items.is_empty() && nil_sizes.is_empty() {
        return Ok(store);
    }
    if nil_sizes.is_empty() {
        let Ok(data) = Data::fetch(mail.seq, items) else {
            return Ok(true);
        };
        out.extend(wire::data_line(data));
        return Ok(store);
    }
    let failed = write_nil_sizes(out, mail.seq, items, &nil_sizes);
    Ok(store || failed)
}

fn write_nil_sizes(
    out: &mut Vec<u8>,
    seq: u32,
    items: Vec<MessageDataItem<'_>>,
    nils: &[(usize, Vec<NonZeroU32>)],
) -> bool {
    let Ok(seq_nz) = NonZeroU32::try_from(seq) else {
        return true;
    };
    let mut body = Vec::new();
    let mut nil_at = 0;
    let mut started = false;
    for (index, item) in items.into_iter().enumerate() {
        while nil_at < nils.len() && nils[nil_at].0 == index {
            push_part(&mut body, &mut started, &nil_size_text(&nils[nil_at].1));
            nil_at += 1;
        }
        let Some(inner) = item_body(seq, item) else {
            return true;
        };
        if started {
            body.push(b' ');
        }
        started = true;
        body.extend(inner);
    }
    while nil_at < nils.len() {
        push_part(&mut body, &mut started, &nil_size_text(&nils[nil_at].1));
        nil_at += 1;
    }
    let mut line = format!("* {seq_nz} FETCH (").into_bytes();
    line.extend(body);
    line.extend_from_slice(b")\r\n");
    out.extend(line);
    false
}

fn push_part(body: &mut Vec<u8>, started: &mut bool, text: &str) {
    if *started {
        body.push(b' ');
    }
    *started = true;
    body.extend(text.as_bytes());
}

fn item_body(seq: u32, item: MessageDataItem<'_>) -> Option<Vec<u8>> {
    let data = Data::fetch(seq, vec![item]).ok()?;
    let bytes = wire::data_line(data);
    let prefix = format!("* {seq} FETCH (").into_bytes();
    if !bytes.starts_with(&prefix) || !bytes.ends_with(b")\r\n") {
        return None;
    }
    Some(bytes[prefix.len()..bytes.len() - 3].to_vec())
}

fn nil_size_text(section: &[NonZeroU32]) -> String {
    let mut text = String::from("BINARY.SIZE[");
    for (index, part) in section.iter().enumerate() {
        if index > 0 {
            text.push('.');
        }
        text.push_str(&part.get().to_string());
    }
    text.push_str("] NIL");
    text
}

fn one_item<'a>(
    mail: &'a Mail,
    name: &MessageDataItemName<'a>,
) -> Result<MessageDataItem<'a>, FetchFail> {
    let item = match name {
        MessageDataItemName::Body => {
            MessageDataItem::Body(structure(&mail.raw).ok_or(FetchFail::Bad)?)
        }
        MessageDataItemName::BodyStructure => {
            MessageDataItem::BodyStructure(structure(&mail.raw).ok_or(FetchFail::Bad)?)
        }
        MessageDataItemName::Envelope => {
            MessageDataItem::Envelope(envelope(&mail.raw).map_err(|_| FetchFail::Item)?)
        }
        MessageDataItemName::Flags => MessageDataItem::Flags(flag_list(&mail.flags)),
        MessageDataItemName::InternalDate => {
            let Some(date) = internal_date(&mail.internaldate) else {
                return Err(FetchFail::Nul);
            };
            MessageDataItem::InternalDate(date)
        }
        MessageDataItemName::Rfc822 => MessageDataItem::Rfc822(masked_nstring(&mail.raw)),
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
        MessageDataItemName::Binary {
            section, partial, ..
        } => binary_item(mail, section, *partial),
        MessageDataItemName::BinarySize { section } => binary_size_item(mail, section)?,
    };
    Ok(item)
}

fn body_ext<'a>(
    mail: &'a Mail,
    section: Option<&Section<'a>>,
    partial: Option<(u32, NonZeroU32)>,
) -> Result<MessageDataItem<'a>, FetchFail> {
    let origin = partial.map(|(start, _)| start);
    let data = if section.is_none() {
        masked_nstring(partial_slice(&mail.raw, partial))
    } else {
        section_nstring(&mail.raw, section, partial)?
    };
    Ok(MessageDataItem::BodyExt {
        section: section.cloned(),
        origin,
        data,
    })
}

fn binary_item<'a>(
    mail: &'a Mail,
    section: &[NonZeroU32],
    partial: Option<(u32, NonZeroU32)>,
) -> MessageDataItem<'a> {
    MessageDataItem::Binary {
        section: section.to_vec(),
        value: binary_value(binary_bytes(&mail.raw, section), partial),
    }
}

fn binary_size_item<'a>(
    mail: &'a Mail,
    section: &[NonZeroU32],
) -> Result<MessageDataItem<'a>, FetchFail> {
    let Some(bytes) = binary_bytes(&mail.raw, section) else {
        return Err(FetchFail::Item);
    };
    Ok(MessageDataItem::BinarySize {
        section: section.to_vec(),
        size: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
    })
}

fn binary_bytes<'a>(raw: &'a [u8], section: &[NonZeroU32]) -> Option<Cow<'a, [u8]>> {
    if section.is_empty() {
        return Some(Cow::Borrowed(raw));
    }
    let parts = Vec1::try_from(section.to_vec()).ok()?;
    section_bytes(raw, Some(&Section::Part(Part(parts))))
}

fn binary_value(bytes: Option<Cow<'_, [u8]>>, partial: Option<(u32, NonZeroU32)>) -> NString8<'_> {
    let Some(bytes) = bytes else {
        return NString8::NString(NString::NIL);
    };
    match bytes {
        Cow::Borrowed(bytes) => literal8(partial_slice(bytes, partial)),
        Cow::Owned(bytes) => {
            let slice = partial_slice(&bytes, partial).to_vec();
            NString8::Literal8(Literal8 {
                data: Cow::Owned(slice),
                mode: LiteralMode::Sync,
            })
        }
    }
}

fn literal8(bytes: &[u8]) -> NString8<'_> {
    NString8::Literal8(Literal8 {
        data: Cow::Borrowed(bytes),
        mode: LiteralMode::Sync,
    })
}

fn masked_nstring(bytes: &[u8]) -> NString<'_> {
    match mask_nul(bytes) {
        Cow::Borrowed(bytes) => nstring(bytes),
        Cow::Owned(bytes) => nstring_vec(bytes),
    }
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
        Err(FetchFail::Item)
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
        let lines = fetch_lines(std::slice::from_ref(&mail), &set, &spec, false).expect("fetch");
        assert!(!lines.store, "store");
        String::from_utf8_lossy(&lines.bytes).into_owned()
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
        let lines = fetch_lines(std::slice::from_ref(&mail), &set, &spec, false).expect("fetch");
        assert!(!lines.store, "store");
        lines.bytes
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
        match fetch_lines(std::slice::from_ref(&mail), &set, &spec, false) {
            Ok(lines) if lines.store => Err(FetchFail::Nul),
            Ok(lines) => Ok(lines.bytes),
            Err(err) => Err(err),
        }
    }

    fn nul_probe() -> Vec<u8> {
        let mut raw = b"Subject: hi\r\n\r\nHi".to_vec();
        raw.push(0);
        raw.extend_from_slice(b"there");
        raw
    }

    #[test]
    fn a_present_nul_is_masked_in_body_and_text_stays_a_store_error() {
        let raw = nul_probe();
        let mut replaced = raw.clone();
        let at = replaced.iter().position(|byte| *byte == 0).expect("nul");
        replaced[at] = 0x80;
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
        let body_lines = one_item_lines(&raw, body).expect("body");
        assert!(
            body_lines
                .windows(replaced.len())
                .any(|window| window == replaced),
            "{body_lines:?}"
        );
        assert!(!body_lines.contains(&0), "{body_lines:?}");
        assert_eq!(one_item_lines(&raw, text), Err(FetchFail::Nul));
        let rfc822 = one_item_lines(&raw, MessageDataItemName::Rfc822).expect("rfc822");
        assert!(
            rfc822
                .windows(replaced.len())
                .any(|window| window == replaced),
            "{rfc822:?}"
        );
        assert!(!rfc822.contains(&0), "{rfc822:?}");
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
        let binary = one_item_lines(
            &raw,
            MessageDataItemName::Binary {
                section: Vec::new(),
                partial: None,
                peek: true,
            },
        )
        .expect("binary");
        let mut needle = format!("~{{{}}}\r\n", raw.len()).into_bytes();
        needle.extend_from_slice(&raw);
        assert!(
            binary.windows(needle.len()).any(|window| window == needle),
            "{binary:?}"
        );
        let clean = b"Subject: hi\r\n\r\nHi\r\n";
        let plain = one_item_lines(
            clean,
            MessageDataItemName::Binary {
                section: Vec::new(),
                partial: None,
                peek: false,
            },
        )
        .expect("binary");
        let mut plain_needle = format!("~{{{}}}\r\n", clean.len()).into_bytes();
        plain_needle.extend_from_slice(clean);
        assert!(
            plain
                .windows(plain_needle.len())
                .any(|window| window == plain_needle),
            "{plain:?}"
        );
        assert!(
            !plain.windows(3).any(|window| window == b"NIL"),
            "{plain:?}"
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
    fn a_missing_binary_part_is_nil_and_an_empty_binary_part_is_empty() {
        let raw = b"Subject: hi\r\n\r\n";
        let missing = one_item_lines(
            raw,
            MessageDataItemName::Binary {
                section: vec![NonZeroU32::new(2).expect("part")],
                partial: None,
                peek: true,
            },
        )
        .expect("missing");
        let missing_text = String::from_utf8_lossy(&missing);
        assert!(missing_text.contains("BINARY[2] NIL"), "{missing_text}");
        assert!(!missing_text.contains("BINARY[2] \"\""), "{missing_text}");
        let empty = one_item_lines(
            raw,
            MessageDataItemName::Binary {
                section: vec![NonZeroU32::new(1).expect("part")],
                partial: None,
                peek: true,
            },
        )
        .expect("empty");
        assert!(
            empty.windows(6).any(|window| window == b"~{0}\r\n"),
            "{empty:?}"
        );
        assert!(
            !empty.windows(3).any(|window| window == b"NIL"),
            "{empty:?}"
        );
    }

    #[test]
    fn a_missing_binary_size_is_nil() {
        let raw = b"Subject: hi\r\n\r\n";
        let missing = one_item_lines(
            raw,
            MessageDataItemName::BinarySize {
                section: vec![NonZeroU32::new(2).expect("part")],
            },
        )
        .expect("missing");
        let missing_text = String::from_utf8_lossy(&missing);
        assert!(
            missing_text.contains("BINARY.SIZE[2] NIL"),
            "{missing_text}"
        );
        assert!(!missing_text.contains("NO"), "{missing_text}");
        let present = one_item_lines(
            raw,
            MessageDataItemName::BinarySize {
                section: Vec::new(),
            },
        )
        .expect("size");
        let present_text = String::from_utf8_lossy(&present);
        assert!(
            present_text.contains(&format!("BINARY.SIZE[] {}", raw.len())),
            "{present_text}"
        );
        assert!(!present_text.contains("NIL"), "{present_text}");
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

    fn plain_body(label: &str, text: &str) -> Vec<u8> {
        format!("Subject: {label}\r\n\r\n{text}").into_bytes()
    }

    fn has_window(hay: &[u8], needle: &[u8]) -> bool {
        !needle.is_empty() && hay.windows(needle.len()).any(|window| window == needle)
    }

    fn fetch_count(hay: &[u8]) -> usize {
        hay.windows(7)
            .filter(|window| *window == b" FETCH ")
            .count()
    }

    fn store_rows(rows: &[(&str, Vec<u8>, &str)]) -> peekbox_store::MemoryStore {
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
        let mails: Vec<MailIn> = rows
            .iter()
            .map(|(id, body, date)| MailIn {
                jmap_id: (*id).to_string(),
                flags: Vec::new(),
                internaldate: (*date).to_string(),
                body: body.clone(),
            })
            .collect();
        let _ = store
            .commit_mailbox("acct", "inbox", &mails, &mail_state)
            .expect("mail");
        store
    }

    #[test]
    fn a_middle_nul_body_does_not_fail_the_range() {
        let first = plain_body("one", "Aaa");
        let mut middle = plain_body("two", "Hi");
        middle.push(0);
        middle.extend_from_slice(b"there");
        let third = plain_body("three", "Ccc");
        let mut replaced = middle.clone();
        let at = replaced.iter().position(|byte| *byte == 0).expect("nul");
        replaced[at] = 0x80;
        let mut imap = crate::Session::authenticated(
            store_rows(&[
                ("A", first.clone(), "2020-01-01T00:00:00Z"),
                ("B", middle.clone(), "2020-01-02T00:00:00Z"),
                ("C", third.clone(), "2020-01-03T00:00:00Z"),
            ]),
            vec!["acct".to_string()],
        );
        let selected = imap.push(b"A1 SELECT INBOX\r\n");
        assert!(has_window(&selected, b"[READ-ONLY]"), "{selected:?}");
        let reply = imap.push(b"A2 FETCH 1:3 (BODY[] RFC822.SIZE)\r\n");
        assert!(has_window(&reply, &first), "{reply:?}");
        assert!(has_window(&reply, &third), "{reply:?}");
        assert!(has_window(&reply, &replaced), "{reply:?}");
        assert!(!has_window(&reply, &middle), "{reply:?}");
        let size = format!("RFC822.SIZE {}", middle.len());
        assert!(has_window(&reply, size.as_bytes()), "{reply:?}");
        assert_eq!(fetch_count(&reply), 3, "{reply:?}");
        assert!(has_window(&reply, b"A2 OK"), "{reply:?}");
        let binary = imap.push(b"A3 FETCH 1:3 BINARY.PEEK[]\r\n");
        let mut needle = format!("~{{{}}}\r\n", middle.len()).into_bytes();
        needle.extend_from_slice(&middle);
        assert!(has_window(&binary, &needle), "{binary:?}");
        assert!(!has_window(&binary, &replaced), "{binary:?}");
        assert_eq!(fetch_count(&binary), 3, "{binary:?}");
        assert!(has_window(&binary, b"A3 OK"), "{binary:?}");
        let caps = String::from_utf8(imap.push(b"A4 CAPABILITY\r\n")).expect("caps");
        let words: Vec<&str> = caps.split_whitespace().collect();
        assert!(words.contains(&"BINARY"), "{caps}");
        assert!(words.contains(&"BINARY.PEEK"), "{caps}");
    }

    #[test]
    fn a_middle_text_nul_does_not_drop_the_other_messages() {
        let first = plain_body("one", "Aaa");
        let mut middle = plain_body("two", "Hi");
        middle.push(0);
        middle.extend_from_slice(b"there");
        let third = plain_body("three", "Ccc");
        let mut imap = crate::Session::authenticated(
            store_rows(&[
                ("A", first, "2020-01-01T00:00:00Z"),
                ("B", middle, "2020-01-02T00:00:00Z"),
                ("C", third, "2020-01-03T00:00:00Z"),
            ]),
            vec!["acct".to_string()],
        );
        let _selected = imap.push(b"A1 SELECT INBOX\r\n");
        let reply = String::from_utf8(imap.push(b"A2 FETCH 1:3 RFC822.TEXT\r\n")).expect("utf8");
        assert_eq!(
            reply.lines().filter(|line| line.contains("FETCH")).count(),
            2,
            "{reply}"
        );
        assert!(reply.contains("Aaa"), "{reply}");
        assert!(reply.contains("Ccc"), "{reply}");
        assert!(!reply.contains("there"), "{reply}");
        assert!(reply.contains("A2 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("OK"), "{reply}");
        assert!(!reply.contains("NIL"), "{reply}");
        assert!(!reply.contains("BAD"), "{reply}");
    }

    fn envelope_body(subject: &[u8]) -> Vec<u8> {
        let mut raw =
            b"Date: Tue, 1 Jan 2020 00:00:00 +0000\r\nFrom: Ada <ada@example.com>\r\nSubject: "
                .to_vec();
        raw.extend_from_slice(subject);
        raw.extend_from_slice(b"\r\n\r\n");
        raw
    }

    #[test]
    fn an_envelope_nul_does_not_fail_the_other_messages() {
        let good = envelope_body(b"hi");
        let mut bad = envelope_body(b"hi");
        let at = bad.iter().position(|byte| *byte == b'i').expect("subject");
        bad.insert(at + 1, 0);
        let mut imap = crate::Session::authenticated(
            store_rows(&[
                ("A", good.clone(), "2020-01-01T00:00:00Z"),
                ("B", bad, "2020-01-02T00:00:00Z"),
                ("C", good, "2020-01-03T00:00:00Z"),
            ]),
            vec!["acct".to_string()],
        );
        let _selected = imap.push(b"A1 SELECT INBOX\r\n");
        let reply =
            String::from_utf8(imap.push(b"A2 FETCH 1:3 (FLAGS ENVELOPE)\r\n")).expect("utf8");
        let lines: Vec<&str> = reply
            .lines()
            .filter(|line| line.contains("FETCH"))
            .collect();
        assert_eq!(lines.len(), 3, "{reply}");
        let bare: Vec<&&str> = lines
            .iter()
            .filter(|line| !line.contains("ENVELOPE"))
            .collect();
        assert_eq!(bare.len(), 1, "{reply}");
        assert!(bare[0].contains("FLAGS"), "{reply}");
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.contains("ENVELOPE"))
                .count(),
            2,
            "{reply}"
        );
        assert!(reply.contains("A2 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("A2 OK"), "{reply}");
        assert!(reply.contains("hi"), "{reply}");
        assert!(!reply.contains('\0'), "{reply}");
    }

    #[test]
    fn a_bad_internal_date_does_not_fail_the_other_messages() {
        let body = b"Subject: hi\r\n\r\n".to_vec();
        let mut imap = crate::Session::authenticated(
            store_rows(&[
                ("A", body.clone(), "2020-01-01T00:00:00Z"),
                ("B", body.clone(), "2026-13-01T00:00:00Z"),
                ("C", body, "2020-01-03T00:00:00Z"),
            ]),
            vec!["acct".to_string()],
        );
        let selected = String::from_utf8(imap.push(b"A1 SELECT INBOX\r\n")).expect("utf8");
        assert!(selected.contains("EXISTS"), "{selected}");
        let reply =
            String::from_utf8(imap.push(b"A2 FETCH 1:3 (FLAGS INTERNALDATE)\r\n")).expect("utf8");
        let lines: Vec<&str> = reply
            .lines()
            .filter(|line| line.contains("FETCH"))
            .collect();
        assert_eq!(lines.len(), 2, "{reply}");
        assert!(lines.iter().all(|line| line.contains("FLAGS")), "{reply}");
        assert!(
            lines.iter().all(|line| line.contains("INTERNALDATE")),
            "{reply}"
        );
        assert!(reply.contains("01-Jan-2020"), "{reply}");
        assert!(reply.contains("03-Jan-2020"), "{reply}");
        assert!(reply.contains("A2 NO"), "{reply}");
        assert!(reply.contains("store"), "{reply}");
        assert!(!reply.contains("OK"), "{reply}");
        let uid = String::from_utf8(imap.push(b"A3 UID FETCH 1:* INTERNALDATE\r\n")).expect("utf8");
        assert!(uid.contains("A3 NO"), "{uid}");
        assert!(uid.contains("store"), "{uid}");
        assert_eq!(
            uid.lines().filter(|line| line.contains("FETCH")).count(),
            2,
            "{uid}"
        );
        assert!(uid.contains("01-Jan-2020"), "{uid}");
        assert!(uid.contains("03-Jan-2020"), "{uid}");
        assert!(!uid.contains("OK"), "{uid}");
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
