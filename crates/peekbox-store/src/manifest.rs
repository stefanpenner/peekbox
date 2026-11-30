//! Mail manifest parse, checks, and canonical JSON.

#[cfg(test)]
use std::cell::Cell;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::Error;

#[cfg(test)]
thread_local! {
    static PARSE_COUNT: Cell<u64> = const { Cell::new(0) };
}

/// Clear the parse count on this thread.
#[cfg(test)]
pub(crate) fn reset_parse_count() {
    PARSE_COUNT.with(|count| count.set(0));
}

/// Return the parse count for this thread.
#[cfg(test)]
pub(crate) fn parse_count() -> u64 {
    PARSE_COUNT.with(Cell::get)
}

/// Manifest role in a commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Changes since the previous tip. No sync tokens.
    Delta,
    /// Full entry list at compact time.
    Snapshot,
    /// Confirms the previous data manifest and its tokens.
    Confirm,
}

impl Kind {
    /// Wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Delta => "delta",
            Self::Snapshot => "snapshot",
            Self::Confirm => "confirm",
        }
    }

    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "delta" => Some(Self::Delta),
            "snapshot" => Some(Self::Snapshot),
            "confirm" => Some(Self::Confirm),
            _ => None,
        }
    }
}

/// Four JMAP sync tokens. The IMAP reader ignores them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JmapState {
    email: String,
    mailbox: String,
    contact_card: String,
    address_book: String,
}

impl JmapState {
    /// Build tokens. Each token is 1 to 256 bytes with no NUL and no ASCII control.
    ///
    /// # Errors
    ///
    /// Returns invalid when a token is empty, too long, or contains a control byte.
    pub fn new(
        email: impl Into<String>,
        mailbox: impl Into<String>,
        contact_card: impl Into<String>,
        address_book: impl Into<String>,
    ) -> Result<Self, Error> {
        let state = Self {
            email: email.into(),
            mailbox: mailbox.into(),
            contact_card: contact_card.into(),
            address_book: address_book.into(),
        };
        state.check()?;
        Ok(state)
    }

    /// Check every token.
    ///
    /// # Errors
    ///
    /// Returns invalid when a token fails the byte rules.
    pub fn check(&self) -> Result<(), Error> {
        for token in [
            &self.email,
            &self.mailbox,
            &self.contact_card,
            &self.address_book,
        ] {
            if !valid_token(token) {
                return Err(Error::invalid("jmap token"));
            }
        }
        Ok(())
    }

    /// `Email` token.
    #[must_use]
    pub fn email(&self) -> &str {
        &self.email
    }

    /// `Mailbox` token.
    #[must_use]
    pub fn mailbox(&self) -> &str {
        &self.mailbox
    }

    /// `ContactCard` token.
    #[must_use]
    pub fn contact_card(&self) -> &str {
        &self.contact_card
    }

    /// `AddressBook` token.
    #[must_use]
    pub fn address_book(&self) -> &str {
        &self.address_book
    }
}

/// One mail entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Stored uid.
    pub uid: u32,
    /// Lowercase SHA-256 hex of the blob.
    pub blob: String,
    /// Flags in raw byte order.
    pub flags: Vec<String>,
    /// UTC internal date.
    pub internaldate: String,
    /// Blob length.
    pub size: u64,
    /// Stable message id.
    pub jmap_id: String,
}

/// One mail manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// Schema version. Always 1.
    pub v: u32,
    /// Sequence number.
    pub seq: u64,
    /// Parent sequence. Zero means there is no parent.
    pub parent: u64,
    /// Delta, snapshot, or confirm.
    pub kind: Kind,
    /// Account id before path encoding.
    pub account: String,
    /// Mailbox id before path encoding.
    pub mailbox: String,
    /// Always 1.
    pub uidvalidity: u32,
    /// Next uid to assign.
    pub uidnext: u32,
    /// Present on snapshot and confirm. Absent on delta.
    pub jmap_state: Option<JmapState>,
    /// Entries sorted by uid.
    pub entries: Vec<Entry>,
}

impl Manifest {
    /// Parse and check a manifest body.
    ///
    /// # Errors
    ///
    /// Returns invalid for bad JSON, unknown fields, or a failed rule.
    pub fn parse(bytes: &[u8]) -> Result<Self, Error> {
        #[cfg(test)]
        PARSE_COUNT.with(|count| count.update(|value| value.saturating_add(1)));
        let raw: RawManifest =
            serde_json::from_slice(bytes).map_err(|_| Error::invalid("manifest json"))?;
        let manifest = raw.into_manifest()?;
        manifest.check_shape(None)?;
        Ok(manifest)
    }

    /// Canonical JSON. Object keys are sorted and there is no extra space.
    ///
    /// # Errors
    ///
    /// Returns invalid when the encoder fails.
    pub fn canonical(&self) -> Result<Vec<u8>, Error> {
        let mut map = Map::new();
        map.insert("account".to_string(), Value::String(self.account.clone()));
        map.insert(
            "entries".to_string(),
            Value::Array(self.entries.iter().map(entry_value).collect()),
        );
        if let Some(state) = &self.jmap_state {
            map.insert("jmap_state".to_string(), state_value(state));
        }
        map.insert(
            "kind".to_string(),
            Value::String(self.kind.as_str().to_string()),
        );
        map.insert("mailbox".to_string(), Value::String(self.mailbox.clone()));
        map.insert("parent".to_string(), Value::from(self.parent));
        map.insert("seq".to_string(), Value::from(self.seq));
        map.insert("uidnext".to_string(), Value::from(self.uidnext));
        map.insert("uidvalidity".to_string(), Value::from(self.uidvalidity));
        map.insert("v".to_string(), Value::from(self.v));
        serde_json::to_vec(&Value::Object(map)).map_err(|_| Error::invalid("canonical manifest"))
    }

    /// Check the manifest. When `expect` is set, account and mailbox must match it.
    ///
    /// A later root may use `parent` 0 and `seq` above 1. That is the commit after an orphan
    /// occupied sequence 1. The normal first root is still `parent` 0 and `seq` 1.
    ///
    /// # Errors
    ///
    /// Returns invalid when a rule fails.
    pub fn check_shape(&self, expect: Option<(&str, &str)>) -> Result<(), Error> {
        if self.v != 1 || self.uidvalidity != 1 || self.uidnext < 1 || self.seq < 1 {
            return Err(Error::invalid("manifest header"));
        }
        if self.parent >= self.seq {
            return Err(Error::invalid("parent seq"));
        }
        if let Some((account, mailbox)) = expect {
            if self.account != account || self.mailbox != mailbox {
                return Err(Error::invalid("account mailbox"));
            }
        }
        if self.account.is_empty() || self.mailbox.is_empty() {
            return Err(Error::invalid("account mailbox"));
        }
        match self.kind {
            Kind::Delta if self.jmap_state.is_some() => return Err(Error::invalid("delta state")),
            Kind::Snapshot | Kind::Confirm => match &self.jmap_state {
                Some(state) => state.check()?,
                None => return Err(Error::invalid("missing state")),
            },
            Kind::Delta => {}
        }
        check_entries(&self.entries, self.uidnext)?;
        Ok(())
    }
}

/// Every named blob exists and the stored size equals `entry.size`.
#[must_use]
pub fn is_complete(
    manifest: &Manifest,
    blob_sizes: &std::collections::BTreeMap<String, u64>,
) -> bool {
    manifest
        .entries
        .iter()
        .all(|entry| blob_sizes.get(&entry.blob) == Some(&entry.size))
}

fn check_entries(entries: &[Entry], uidnext: u32) -> Result<(), Error> {
    let mut ids = std::collections::BTreeSet::new();
    let mut prev_uid = 0;
    for entry in entries {
        if entry.uid <= prev_uid || entry.uid >= uidnext {
            return Err(Error::invalid("uid"));
        }
        prev_uid = entry.uid;
        if !ids.insert(entry.jmap_id.clone()) || !valid_jmap_id(&entry.jmap_id) {
            return Err(Error::invalid("jmap_id"));
        }
        if !is_hex64(&entry.blob) {
            return Err(Error::invalid("blob"));
        }
        if !valid_date(&entry.internaldate) || !flags_ok(&entry.flags) {
            return Err(Error::invalid("entry meta"));
        }
    }
    Ok(())
}

fn flags_ok(flags: &[String]) -> bool {
    flags
        .windows(2)
        .all(|pair| pair[0].as_bytes() < pair[1].as_bytes())
        && flags.iter().all(|flag| valid_flag(flag))
}

/// `true` when the flag matches the contract and is not `\Recent`.
#[must_use]
pub fn valid_flag(flag: &str) -> bool {
    if flag == "\\Recent" {
        return false;
    }
    let bytes = flag.as_bytes();
    if bytes.first() == Some(&b'\\') {
        return (2..=32).contains(&bytes.len())
            && bytes[1].is_ascii_alphabetic()
            && bytes[2..].iter().all(u8::is_ascii_alphanumeric);
    }
    (1..=64).contains(&bytes.len()) && bytes.iter().all(|byte| is_keyword_atom(*byte))
}

/// `ATOM-CHAR` is `%x21-7E` except the IMAP atom-specials.
fn is_keyword_atom(byte: u8) -> bool {
    matches!(byte, 0x21..=0x7e)
        && !matches!(byte, b'(' | b')' | b'{' | b'%' | b'*' | b'"' | b'\\' | b']')
}

/// `true` when the date matches the contract pattern.
#[must_use]
pub fn valid_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 20 {
        return false;
    }
    let digits =
        |start: usize, len: usize| bytes[start..start + len].iter().all(u8::is_ascii_digit);
    digits(0, 4)
        && bytes[4] == b'-'
        && digits(5, 2)
        && bytes[7] == b'-'
        && digits(8, 2)
        && bytes[10] == b'T'
        && digits(11, 2)
        && bytes[13] == b':'
        && digits(14, 2)
        && bytes[16] == b':'
        && digits(17, 2)
        && bytes[19] == b'Z'
}

/// `true` for 1 to 200 bytes and no NUL.
#[must_use]
pub fn valid_jmap_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=200).contains(&bytes.len()) && !bytes.contains(&0)
}

/// `true` for 64 lowercase hex characters.
#[must_use]
pub fn is_hex64(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn valid_token(text: &str) -> bool {
    let bytes = text.as_bytes();
    (1..=256).contains(&bytes.len()) && bytes.iter().all(|b| *b >= 0x20 && *b != 0x7f)
}

fn entry_value(entry: &Entry) -> Value {
    let mut map = Map::new();
    map.insert("blob".to_string(), Value::String(entry.blob.clone()));
    map.insert(
        "flags".to_string(),
        Value::Array(entry.flags.iter().cloned().map(Value::String).collect()),
    );
    map.insert(
        "internaldate".to_string(),
        Value::String(entry.internaldate.clone()),
    );
    map.insert("jmap_id".to_string(), Value::String(entry.jmap_id.clone()));
    map.insert("size".to_string(), Value::from(entry.size));
    map.insert("uid".to_string(), Value::from(entry.uid));
    Value::Object(map)
}

pub(crate) fn json_state<'de, D>(deserializer: D) -> Result<Option<RawState>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Err(serde::de::Error::custom("null jmap_state"));
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

pub(crate) fn state_value(state: &JmapState) -> Value {
    let mut map = Map::new();
    map.insert(
        "AddressBook".to_string(),
        Value::String(state.address_book.clone()),
    );
    map.insert(
        "ContactCard".to_string(),
        Value::String(state.contact_card.clone()),
    );
    map.insert("Email".to_string(), Value::String(state.email.clone()));
    map.insert("Mailbox".to_string(), Value::String(state.mailbox.clone()));
    Value::Object(map)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    v: u32,
    seq: u64,
    parent: u64,
    kind: String,
    account: String,
    mailbox: String,
    uidvalidity: u32,
    uidnext: u32,
    #[serde(default, deserialize_with = "json_state")]
    jmap_state: Option<RawState>,
    entries: Vec<RawEntry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawState {
    #[serde(rename = "Email")]
    pub(crate) email: String,
    #[serde(rename = "Mailbox")]
    pub(crate) mailbox: String,
    #[serde(rename = "ContactCard")]
    pub(crate) contact_card: String,
    #[serde(rename = "AddressBook")]
    pub(crate) address_book: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawEntry {
    uid: u32,
    blob: String,
    flags: Vec<String>,
    internaldate: String,
    size: u64,
    jmap_id: String,
}

impl RawManifest {
    fn into_manifest(self) -> Result<Manifest, Error> {
        let kind = Kind::parse(&self.kind).ok_or_else(|| Error::invalid("kind"))?;
        let jmap_state = match self.jmap_state {
            Some(state) => Some(JmapState::new(
                state.email,
                state.mailbox,
                state.contact_card,
                state.address_book,
            )?),
            None => None,
        };
        Ok(Manifest {
            v: self.v,
            seq: self.seq,
            parent: self.parent,
            kind,
            account: self.account,
            mailbox: self.mailbox,
            uidvalidity: self.uidvalidity,
            uidnext: self.uidnext,
            jmap_state,
            entries: self
                .entries
                .into_iter()
                .map(|entry| Entry {
                    uid: entry.uid,
                    blob: entry.blob,
                    flags: entry.flags,
                    internaldate: entry.internaldate,
                    size: entry.size,
                    jmap_id: entry.jmap_id,
                })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{valid_flag, Entry, Kind, Manifest};

    #[test]
    fn recent_and_bad_flags_fail() {
        assert!(!valid_flag("\\Recent"));
        assert!(valid_flag("\\Seen"));
        assert!(valid_flag("$Forwarded"));
        assert!(!valid_flag(""));
        assert!(!valid_flag(" has space"));
    }

    fn manifest_with_flag(flag: &str) -> Manifest {
        Manifest {
            v: 1,
            seq: 1,
            parent: 0,
            kind: Kind::Delta,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext: 2,
            jmap_state: None,
            entries: vec![Entry {
                uid: 1,
                blob: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
                    .to_string(),
                flags: vec![flag.to_string()],
                internaldate: "2026-11-27T00:00:00Z".to_string(),
                size: 5,
                jmap_id: "A".to_string(),
            }],
        }
    }

    #[test]
    fn a_keyword_of_64_bytes_passes_check_shape() {
        let manifest = manifest_with_flag(&"a".repeat(64));
        assert_eq!(manifest.uidnext, 2);
        assert!(manifest.check_shape(None).is_ok());
        assert!(manifest_with_flag(&"a".repeat(65))
            .check_shape(None)
            .is_err());
        assert!(manifest_with_flag("a+b").check_shape(None).is_ok());
        assert!(manifest_with_flag("*").check_shape(None).is_err());
        assert!(!valid_flag(&format!("\\{}", "A".repeat(63))));
    }

    #[test]
    fn delta_rejects_state_and_unknown_fields() {
        let body = br#"{"account":"acct","entries":[],"jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"delta","mailbox":"box","parent":0,"seq":1,"uidnext":1,"uidvalidity":1,"v":1}"#;
        assert!(Manifest::parse(body).is_err());
        let extra = br#"{"account":"acct","entries":[],"extra":1,"kind":"snapshot","mailbox":"box","parent":0,"seq":1,"uidnext":1,"uidvalidity":1,"v":1}"#;
        assert!(Manifest::parse(extra).is_err());
        let null_state = br#"{"account":"acct","entries":[],"jmap_state":null,"kind":"delta","mailbox":"box","parent":0,"seq":1,"uidnext":1,"uidvalidity":1,"v":1}"#;
        assert!(Manifest::parse(null_state).is_err());
        let absent = br#"{"account":"acct","entries":[],"kind":"delta","mailbox":"box","parent":0,"seq":1,"uidnext":1,"uidvalidity":1,"v":1}"#;
        let parsed = Manifest::parse(absent).unwrap();
        assert_eq!(parsed.kind, Kind::Delta);
        assert!(parsed.jmap_state.is_none());
        let high_parent = br#"{"account":"acct","entries":[],"jmap_state":{"AddressBook":"a1","ContactCard":"c1","Email":"s1","Mailbox":"m1"},"kind":"snapshot","mailbox":"box","parent":7,"seq":5,"uidnext":1,"uidvalidity":1,"v":1}"#;
        assert!(Manifest::parse(high_parent).is_err());
        assert_eq!(Kind::Delta.as_str(), "delta");
    }
}
