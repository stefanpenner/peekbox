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

pub(crate) fn fetch_lines(
    mails: &[Mail],
    set: &SequenceSet,
    spec: &MacroOrMessageDataItemNames<'_>,
    uid: bool,
) -> Result<Vec<u8>, ()> {
    let names = item_names(spec, uid);
    if names.iter().any(is_binary) {
        return Err(());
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
) -> Result<(), ()> {
    let mut items = Vec::new();
    for name in names {
        if let Some(item) = one_item(mail, name)? {
            items.push(item);
        }
    }
    let Ok(data) = Data::fetch(mail.seq, items) else {
        return Ok(());
    };
    out.extend(wire::data_line(data));
    Ok(())
}

fn one_item<'a>(
    mail: &'a Mail,
    name: &MessageDataItemName<'a>,
) -> Result<Option<MessageDataItem<'a>>, ()> {
    let item = match name {
        MessageDataItemName::Body => MessageDataItem::Body(structure(&mail.raw).ok_or(())?),
        MessageDataItemName::BodyStructure => {
            MessageDataItem::BodyStructure(structure(&mail.raw).ok_or(())?)
        }
        MessageDataItemName::Envelope => MessageDataItem::Envelope(envelope(&mail.raw)),
        MessageDataItemName::Flags => MessageDataItem::Flags(flag_list(&mail.flags)),
        MessageDataItemName::InternalDate => {
            let Some(date) = internal_date(&mail.internaldate) else {
                return Ok(None);
            };
            MessageDataItem::InternalDate(date)
        }
        MessageDataItemName::Rfc822 => MessageDataItem::Rfc822(nstring(&mail.raw)),
        MessageDataItemName::Rfc822Header => {
            MessageDataItem::Rfc822Header(header_nstring(&mail.raw))
        }
        MessageDataItemName::Rfc822Size => {
            MessageDataItem::Rfc822Size(u32::try_from(mail.size).unwrap_or(u32::MAX))
        }
        MessageDataItemName::Rfc822Text => {
            MessageDataItem::Rfc822Text(nstring(crate::body::body_bytes(&mail.raw)))
        }
        MessageDataItemName::Uid => {
            MessageDataItem::Uid(NonZeroU32::try_from(mail.uid).map_err(|_| ())?)
        }
        MessageDataItemName::BodyExt {
            section, partial, ..
        } => body_ext(mail, section.as_ref(), *partial),
        MessageDataItemName::Binary { .. } | MessageDataItemName::BinarySize { .. } => {
            return Err(())
        }
    };
    Ok(Some(item))
}

fn body_ext<'a>(
    mail: &'a Mail,
    section: Option<&Section<'a>>,
    partial: Option<(u32, NonZeroU32)>,
) -> MessageDataItem<'a> {
    let origin = partial.map(|(start, _)| start);
    let data = section_nstring(&mail.raw, section, partial);
    MessageDataItem::BodyExt {
        section: section.cloned(),
        origin,
        data,
    }
}

fn section_nstring<'a>(
    raw: &'a [u8],
    section: Option<&Section<'_>>,
    partial: Option<(u32, NonZeroU32)>,
) -> NString<'a> {
    let Some(bytes) = section_bytes(raw, section) else {
        return NString::NIL;
    };
    match bytes {
        Cow::Borrowed(bytes) => nstring(partial_slice(bytes, partial)),
        Cow::Owned(bytes) => nstring_vec(partial_slice(&bytes, partial).to_vec()),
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

fn header_nstring(raw: &[u8]) -> NString<'static> {
    nstring_vec(owned_section(raw, Some(&Section::Header(None))))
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

    use super::fetch_lines;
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
}
