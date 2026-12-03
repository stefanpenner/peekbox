//! Header, body, envelope, and structure views of one raw message.

use std::borrow::Cow;

use chrono::{DateTime as ChronoDate, Timelike};
use imap_codec::imap_types::body::{BasicFields, Body, BodyStructure, SpecificFields};
use imap_codec::imap_types::core::{IString, NString};
use imap_codec::imap_types::datetime::DateTime;
use imap_codec::imap_types::envelope::{Address, Envelope};
use imap_codec::imap_types::fetch::{Part, Section};

pub(crate) struct Field {
    name: Vec<u8>,
    value: Vec<u8>,
    raw: Vec<u8>,
}

pub(crate) fn nstring(bytes: &[u8]) -> NString<'_> {
    NString::try_from(bytes).unwrap_or(NString::NIL)
}

/// Replace each NUL byte with `0x80`. The length stays the same.
#[must_use]
pub(crate) fn mask_nul(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !bytes.contains(&0) {
        return Cow::Borrowed(bytes);
    }
    let mut owned = bytes.to_vec();
    for byte in &mut owned {
        if *byte == 0 {
            *byte = 0x80;
        }
    }
    Cow::Owned(owned)
}

pub(crate) fn nstring_vec(bytes: Vec<u8>) -> NString<'static> {
    NString::try_from(bytes).unwrap_or(NString::NIL)
}

pub(crate) fn internal_date(text: &str) -> Option<DateTime> {
    let parsed = ChronoDate::parse_from_rfc3339(text).ok()?;
    let aligned = parsed.with_nanosecond(0)?;
    DateTime::try_from(aligned).ok()
}

pub(crate) fn internal_day(text: &str) -> Option<chrono::NaiveDate> {
    ChronoDate::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.date_naive())
}

pub(crate) fn sent_day(raw: &[u8]) -> Option<chrono::NaiveDate> {
    let value = header_value(raw, b"date")?;
    let text = String::from_utf8_lossy(&value);
    ChronoDate::parse_from_rfc2822(&text)
        .ok()
        .map(|date| date.date_naive())
}

pub(crate) fn header_has(raw: &[u8], name: &[u8], needle: &[u8]) -> bool {
    fields(raw).into_iter().any(|field| {
        field.name.eq_ignore_ascii_case(name)
            && (needle.is_empty() || contains_ci(&field.value, needle))
    })
}

pub(crate) fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    hay.windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

pub(crate) fn body_bytes(raw: &[u8]) -> &[u8] {
    split_at_blank(raw).map_or(b"", |at| &raw[at + 4..])
}

/// `None` means the section is absent. `Some` empty bytes means the section is present and empty.
pub(crate) fn section_bytes<'a>(
    raw: &'a [u8],
    section: Option<&Section<'_>>,
) -> Option<Cow<'a, [u8]>> {
    match section {
        None => Some(Cow::Borrowed(raw)),
        Some(Section::Text(part)) if part_ok(part.as_ref()) => Some(Cow::Borrowed(body_bytes(raw))),
        Some(Section::Part(part)) if part_one(part) => Some(Cow::Borrowed(body_bytes(raw))),
        Some(Section::Mime(part)) if part_one(part) => Some(Cow::Owned(mime_fields(raw))),
        Some(
            section @ (Section::Header(part)
            | Section::HeaderFields(part, _)
            | Section::HeaderFieldsNot(part, _)),
        ) if part_ok(part.as_ref()) => Some(Cow::Owned(owned_section(raw, Some(section)))),
        Some(_) => None,
    }
}

pub(crate) fn owned_section(raw: &[u8], section: Option<&Section<'_>>) -> Vec<u8> {
    match section {
        Some(Section::Header(part)) if part_ok(part.as_ref()) => header_block(raw),
        Some(Section::HeaderFields(part, names)) if part_ok(part.as_ref()) => {
            filter_headers(raw, names.as_ref(), true)
        }
        Some(Section::HeaderFieldsNot(part, names)) if part_ok(part.as_ref()) => {
            filter_headers(raw, names.as_ref(), false)
        }
        _ => Vec::new(),
    }
}

/// A present header value is not an `NString`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PresentField;

pub(crate) fn envelope(raw: &[u8]) -> Result<Envelope<'static>, PresentField> {
    let parsed = fields(raw);
    let from = addresses(&field_text(&parsed, b"from"))?;
    let sender = or_from(&addresses(&field_text(&parsed, b"sender"))?, &from);
    let reply_to = or_from(&addresses(&field_text(&parsed, b"reply-to"))?, &from);
    Ok(Envelope {
        date: optional_nstring(&field_text(&parsed, b"date"))?,
        subject: optional_nstring(&field_text(&parsed, b"subject"))?,
        from,
        sender,
        reply_to,
        to: addresses(&field_text(&parsed, b"to"))?,
        cc: addresses(&field_text(&parsed, b"cc"))?,
        bcc: addresses(&field_text(&parsed, b"bcc"))?,
        in_reply_to: optional_nstring(&field_text(&parsed, b"in-reply-to"))?,
        message_id: optional_nstring(&field_text(&parsed, b"message-id"))?,
    })
}

pub(crate) fn structure(raw: &[u8]) -> Option<BodyStructure<'static>> {
    let parsed = fields(raw);
    let (media, subtype, params) = content_type(&field_text(&parsed, b"content-type"));
    let encoding = field_text(&parsed, b"content-transfer-encoding");
    let encoding = if encoding.is_empty() {
        default_encoding(body_bytes(raw))
    } else {
        encoding
    };
    let body = body_bytes(raw);
    let size = u32::try_from(body.len()).ok()?;
    let lines = count_newlines(body);
    let basic = BasicFields {
        parameter_list: params,
        id: NString::NIL,
        description: NString::NIL,
        content_transfer_encoding: istr(&encoding)?,
        size,
    };
    let specific = if media.eq_ignore_ascii_case("text") {
        SpecificFields::Text {
            subtype: istr(&subtype)?,
            number_of_lines: lines,
        }
    } else {
        SpecificFields::Basic {
            r#type: istr(&media)?,
            subtype: istr(&subtype)?,
        }
    };
    Some(BodyStructure::Single {
        body: Body { basic, specific },
        extension_data: None,
    })
}

fn header_value(raw: &[u8], name: &[u8]) -> Option<Vec<u8>> {
    fields(raw)
        .into_iter()
        .find(|field| field.name.eq_ignore_ascii_case(name))
        .map(|field| field.value)
}

#[cfg(test)]
fn header_text(raw: &[u8], name: &[u8]) -> String {
    field_text(&fields(raw), name)
}

fn field_text(parsed: &[Field], name: &[u8]) -> String {
    parsed
        .iter()
        .find(|field| field.name.eq_ignore_ascii_case(name))
        .map_or(String::new(), |field| {
            String::from_utf8_lossy(&field.value).into_owned()
        })
}

fn fields(raw: &[u8]) -> Vec<Field> {
    let head = split_at_blank(raw).map_or(raw, |at| &raw[..at]);
    let mut out: Vec<Field> = Vec::new();
    for line in head.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line
            .first()
            .is_some_and(|byte| *byte == b' ' || *byte == b'\t')
        {
            if let Some(last) = out.last_mut() {
                last.raw.extend_from_slice(line);
                last.raw.extend_from_slice(b"\r\n");
                // A fold is CRLF plus whitespace. Drop the CRLF. Keep the whitespace.
                last.value.extend_from_slice(line);
            }
            continue;
        }
        let Some(colon) = line.iter().position(|byte| *byte == b':') else {
            continue;
        };
        let mut raw_line = line.to_vec();
        raw_line.extend_from_slice(b"\r\n");
        out.push(Field {
            name: ascii_lower(&line[..colon]),
            value: trim_bytes(&line[colon + 1..]).to_vec(),
            raw: raw_line,
        });
    }
    out
}

fn header_block(raw: &[u8]) -> Vec<u8> {
    let Some(at) = split_at_blank(raw) else {
        return raw.to_vec();
    };
    let mut out = raw[..at].to_vec();
    out.extend_from_slice(b"\r\n\r\n");
    out
}

fn mime_fields(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for field in fields(raw) {
        if field.name.starts_with(b"content-") {
            out.extend_from_slice(&field.raw);
        }
    }
    if !out.is_empty() && split_at_blank(raw).is_some() {
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn filter_headers<T: AsRef<[u8]>>(raw: &[u8], names: &[T], keep: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for field in fields(raw) {
        let hit = names
            .iter()
            .any(|name| field.name.eq_ignore_ascii_case(name.as_ref()));
        if hit == keep {
            out.extend_from_slice(&field.raw);
        }
    }
    if split_at_blank(raw).is_some() {
        out.extend_from_slice(b"\r\n");
    }
    out
}

fn split_at_blank(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|window| window == b"\r\n\r\n")
}

fn part_ok(part: Option<&Part>) -> bool {
    part.is_none_or(part_one)
}

fn part_one(part: &Part) -> bool {
    let nums = part.0.as_ref();
    nums.len() == 1 && nums[0].get() == 1
}

fn addresses(value: &str) -> Result<Vec<Address<'static>>, PresentField> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in split_addresses(value) {
        if let Some(address) = one_address(part)? {
            out.push(address);
        }
    }
    Ok(out)
}

fn or_from(value: &[Address<'static>], from: &[Address<'static>]) -> Vec<Address<'static>> {
    if value.is_empty() {
        from.to_vec()
    } else {
        value.to_vec()
    }
}

fn split_addresses(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    // A comma inside quotes stays in one address. A backslash escapes the next byte.
    for (index, byte) in value.bytes().enumerate() {
        if escaped {
            escaped = false;
        } else if quoted {
            match byte {
                b'\\' => escaped = true,
                b'"' => quoted = false,
                _ => {}
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'<' => depth += 1,
                b'>' if depth > 0 => depth -= 1,
                b',' if depth == 0 => {
                    parts.push(&value[start..index]);
                    start = index + 1;
                }
                _ => {}
            }
        }
    }
    parts.push(&value[start..]);
    parts
}

fn one_address(text: &str) -> Result<Option<Address<'static>>, PresentField> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let Some((name, spec)) = angle_name(text) else {
        return Ok(None);
    };
    let (mailbox, host) = match spec.rfind('@') {
        Some(at) => (&spec[..at], Some(&spec[at + 1..])),
        None => (spec, None),
    };
    let host = match host {
        Some(host) => optional_nstring(host)?,
        None => NString::NIL,
    };
    Ok(Some(Address {
        name: optional_nstring(name)?,
        adl: NString::NIL,
        mailbox: optional_nstring(mailbox)?,
        host,
    }))
}

fn angle_name(text: &str) -> Option<(&str, &str)> {
    let Some(start) = text.find('<') else {
        return Some(("", text));
    };
    let end = text[start + 1..].find('>')? + start + 1;
    let name = text[..start].trim().trim_matches('"');
    Some((name, text[start + 1..end].trim()))
}

fn optional_nstring(text: &str) -> Result<NString<'static>, PresentField> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(NString::NIL);
    }
    NString::try_from(text.to_string()).map_err(|_| PresentField)
}

fn content_type(text: &str) -> (String, String, Vec<(IString<'static>, IString<'static>)>) {
    if text.is_empty() {
        return ("text".to_string(), "plain".to_string(), Vec::new());
    }
    let mut parts = text.split(';');
    let media = parts.next().unwrap_or("text/plain").trim();
    let (typ, sub) = media.split_once('/').unwrap_or(("text", "plain"));
    let mut params = Vec::new();
    for part in parts {
        let Some((key, value)) = part.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        let (Some(key), Some(value)) = (istr(key), istr(value)) else {
            continue;
        };
        params.push((key, value));
    }
    (typ.to_string(), sub.to_string(), params)
}

fn count_newlines(body: &[u8]) -> u32 {
    let mut lines = 0u32;
    for byte in body {
        if *byte == b'\n' {
            lines = lines.saturating_add(1);
        }
    }
    lines
}

fn default_encoding(body: &[u8]) -> String {
    if body.iter().all(|byte| *byte < 128) {
        "7bit".to_string()
    } else {
        "8bit".to_string()
    }
}

fn istr(text: &str) -> Option<IString<'static>> {
    IString::try_from(text.to_string()).ok()
}

fn ascii_lower(bytes: &[u8]) -> Vec<u8> {
    bytes.iter().map(u8::to_ascii_lowercase).collect()
}

fn trim_bytes(bytes: &[u8]) -> &[u8] {
    let start = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !byte.is_ascii_whitespace())
        .map_or(start, |at| at + 1);
    &bytes[start..end]
}

#[cfg(test)]
mod tests {
    use imap_codec::imap_types::core::NString;
    use imap_codec::imap_types::envelope::Address;

    use super::{envelope, header_text};

    fn shown<'a>(value: &'a NString<'_>) -> &'a [u8] {
        value.0.as_ref().map_or(b"", AsRef::as_ref)
    }

    fn assert_address(address: &Address<'_>, name: &str, mailbox: &str, host: &str) {
        assert_eq!(shown(&address.name), name.as_bytes());
        assert_eq!(address.adl, NString::NIL);
        assert_eq!(shown(&address.mailbox), mailbox.as_bytes());
        assert_eq!(shown(&address.host), host.as_bytes());
    }

    #[test]
    fn a_folded_from_keeps_the_space() {
        let raw = b"From: Ada\r\n Lovelace <ada@example.com>\r\n\r\n";
        assert_eq!(header_text(raw, b"from"), "Ada Lovelace <ada@example.com>");
    }

    #[test]
    fn a_quoted_comma_in_from_is_one_address() {
        let raw = b"From: \"Smith, Ada\" <ada@example.com>\r\n\r\n";
        let env = envelope(raw).expect("envelope");
        let from = env.from.first().expect("from");
        assert_eq!(env.from.len(), 1);
        assert_address(from, "Smith, Ada", "ada", "example.com");
        assert_eq!(env.sender.len(), 1);
        assert_address(&env.sender[0], "Smith, Ada", "ada", "example.com");
        assert_eq!(env.reply_to.len(), 1);
        assert_address(&env.reply_to[0], "Smith, Ada", "ada", "example.com");
    }

    #[test]
    fn a_quoted_comma_in_sender_and_reply_to_is_one_address() {
        let raw = b"\
From: Bob <bob@example.com>\r\n\
Sender: \"Smith, Ada\" <ada@example.com>\r\n\
Reply-To: \"Smith, Ada\" <ada@example.com>\r\n\
\r\n";
        let env = envelope(raw).expect("envelope");
        assert_eq!(env.from.len(), 1);
        assert_address(&env.from[0], "Bob", "bob", "example.com");
        assert_eq!(env.sender.len(), 1);
        assert_address(&env.sender[0], "Smith, Ada", "ada", "example.com");
        assert_eq!(env.reply_to.len(), 1);
        assert_address(&env.reply_to[0], "Smith, Ada", "ada", "example.com");
    }

    #[test]
    fn two_plain_addresses_still_split() {
        let raw = b"From: Ada <ada@example.com>, Bob <bob@example.com>\r\n\r\n";
        let env = envelope(raw).expect("envelope");
        assert_eq!(env.from.len(), 2);
        assert_address(&env.from[0], "Ada", "ada", "example.com");
        assert_address(&env.from[1], "Bob", "bob", "example.com");
    }

    #[test]
    fn a_comma_inside_angles_stays_in_one_address() {
        let raw = b"From: Ada <not,split@example.com>, Bob <bob@example.com>\r\n\r\n";
        let env = envelope(raw).expect("envelope");
        assert_eq!(env.from.len(), 2);
        assert_address(&env.from[0], "Ada", "not,split", "example.com");
        assert_address(&env.from[1], "Bob", "bob", "example.com");
    }

    #[test]
    fn an_escaped_quote_keeps_the_comma_in_one_address() {
        let raw = b"From: \"Smith\\\", Ada\" <ada@example.com>\r\n\r\n";
        let env = envelope(raw).expect("envelope");
        assert_eq!(env.from.len(), 1);
        assert_address(&env.from[0], "Smith\\\", Ada", "ada", "example.com");
    }

    #[test]
    fn a_backslash_outside_quotes_still_splits() {
        let raw = b"From: Ada <ada@example.com>\\, Bob <bob@example.com>\r\n\r\n";
        let env = envelope(raw).expect("envelope");
        assert_eq!(env.from.len(), 2);
        assert_address(&env.from[0], "Ada", "ada", "example.com");
        assert_address(&env.from[1], "Bob", "bob", "example.com");
    }

    #[test]
    fn a_present_nul_in_a_quoted_name_is_an_error() {
        let raw = b"From: \"Smith\0, Ada\" <ada@example.com>\r\n\r\n";
        assert!(envelope(raw).is_err());
    }

    #[test]
    fn hostile_address_text_does_not_panic() {
        let samples: [&[u8]; 8] = [
            b"From: \r\n\r\n",
            b"From: \"\r\n\r\n",
            b"From: \"\\\r\n\r\n",
            b"From: \"Smith, Ada\r\n\r\n",
            b"From: <>\r\n\r\n",
            b"From: Ada <ada@example.com>,\r\n\r\n",
            b"From: ,,,\r\n\r\n",
            b"From: \"a\\,b\" <a@b.com>\r\n\r\n",
        ];
        for sample in samples {
            let _ = envelope(sample);
        }
    }
}
