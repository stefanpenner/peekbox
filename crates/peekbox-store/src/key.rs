//! Object keys for the v1 Garage layout.

use sha2::{Digest, Sha256};

/// A safe token stays as itself. Every other id becomes `x` plus lowercase hex.
///
/// A safe token matches `^[A-Za-z0-9_-]{1,128}$` and is not `x` plus an even run of
/// lowercase hex. That second shape is the encoding, so a token with that shape is
/// encoded again. Each distinct id then has one key.
#[must_use]
pub fn path_id(id: &str) -> String {
    if is_token(id) && !is_encoded_form(id) {
        return id.to_string();
    }
    let mut out = String::from("x");
    out.push_str(&hex_encode(id.as_bytes()));
    out
}

/// Lowercase hex SHA-256.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

/// First 16 hex characters of the SHA-256.
#[must_use]
pub fn hash16(bytes: &[u8]) -> String {
    let hex = sha256_hex(bytes);
    let (head, _) = hex.split_at(16);
    head.to_string()
}

/// Join a prefix and a relative key. An empty prefix has no slash.
#[must_use]
pub fn join(prefix: &str, rest: &str) -> String {
    if prefix.is_empty() {
        rest.to_string()
    } else {
        format!("{prefix}/{rest}")
    }
}

/// Blob object key.
#[must_use]
pub fn blob_key(prefix: &str, hash: &str) -> String {
    let hh = hash.get(..2).unwrap_or("");
    join(prefix, &format!("blobs/sha256/{hh}/{hash}"))
}

/// Contact blob object key.
#[must_use]
pub fn contact_blob_key(prefix: &str, account: &str, hash: &str) -> String {
    let hh = hash.get(..2).unwrap_or("");
    let account = path_id(account);
    join(
        prefix,
        &format!("contacts/{account}/blobs/sha256/{hh}/{hash}"),
    )
}

/// Mail manifest object key.
#[must_use]
pub fn manifest_key(prefix: &str, account: &str, mailbox: &str, seq: u64, hash16: &str) -> String {
    join(
        prefix,
        &format!(
            "manifests/{}/{}/{}-{hash16}.json",
            path_id(account),
            path_id(mailbox),
            seq20(seq)
        ),
    )
}

/// Directory prefix for one mailbox manifest set. No trailing slash.
#[must_use]
pub fn manifest_prefix(prefix: &str, account: &str, mailbox: &str) -> String {
    join(
        prefix,
        &format!("manifests/{}/{}", path_id(account), path_id(mailbox)),
    )
}

/// All mailbox manifests for an account.
#[must_use]
pub fn account_manifest_prefix(prefix: &str, account: &str) -> String {
    join(prefix, &format!("manifests/{}", path_id(account)))
}

/// Pointer hint key.
#[must_use]
pub fn pointer_key(prefix: &str, account: &str, mailbox: &str) -> String {
    join(
        prefix,
        &format!("pointers/{}/{}", path_id(account), path_id(mailbox)),
    )
}

/// Mailbox-list snapshot key.
#[must_use]
pub fn mailbox_snapshot_key(prefix: &str, account: &str, seq: u64, hash16: &str) -> String {
    join(
        prefix,
        &format!(
            "mailboxes/{}/snapshots/{}-{hash16}.json",
            path_id(account),
            seq20(seq)
        ),
    )
}

/// Mailbox-list directory prefix.
#[must_use]
pub fn mailbox_list_prefix(prefix: &str, account: &str) -> String {
    join(prefix, &format!("mailboxes/{}/snapshots", path_id(account)))
}

/// Mailbox-list pointer key.
#[must_use]
pub fn mailbox_pointer_key(prefix: &str, account: &str) -> String {
    join(prefix, &format!("mailboxes/{}/pointer", path_id(account)))
}

/// Contact snapshot key.
#[must_use]
pub fn contact_snapshot_key(prefix: &str, account: &str, seq: u64, hash16: &str) -> String {
    join(
        prefix,
        &format!(
            "contacts/{}/snapshots/{}-{hash16}.json",
            path_id(account),
            seq20(seq)
        ),
    )
}

/// Contact snapshot directory prefix.
#[must_use]
pub fn contact_snapshot_prefix(prefix: &str, account: &str) -> String {
    join(prefix, &format!("contacts/{}/snapshots", path_id(account)))
}

/// Contact pointer key.
#[must_use]
pub fn contact_pointer_key(prefix: &str, account: &str) -> String {
    join(prefix, &format!("contacts/{}/pointer", path_id(account)))
}

/// Admin prune object. The writer may replace this object.
#[must_use]
pub fn admin_prune_key(prefix: &str, account: &str, mailbox: &str) -> String {
    join(
        prefix,
        &format!("admin/{}/{}/prune.json", path_id(account), path_id(mailbox)),
    )
}

/// `seq` as 20 digits.
#[must_use]
pub fn seq20(seq: u64) -> String {
    format!("{seq:020}")
}

/// Parsed `{seq20}-{hash16}.json` file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeqFile<'a> {
    /// Sequence number.
    pub seq: u64,
    /// First 16 hex characters of the body hash.
    pub hash16: &'a str,
}

/// Parse a sequence file name.
#[must_use]
pub fn parse_seq_file(name: &str) -> Option<SeqFile<'_>> {
    let stem = name.strip_suffix(".json")?;
    let (seq, hash16) = stem.split_once('-')?;
    if seq.len() != 20 || hash16.len() != 16 {
        return None;
    }
    if !seq.bytes().all(|b| b.is_ascii_digit()) || !is_hex(hash16) {
        return None;
    }
    Some(SeqFile {
        seq: seq.parse().ok()?,
        hash16,
    })
}

/// Mail manifest identity parsed from a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManifestKey<'a> {
    /// Path account segment.
    pub account: &'a str,
    /// Path mailbox segment.
    pub mailbox: &'a str,
    /// Sequence number.
    pub seq: u64,
    /// Hash prefix.
    pub hash16: &'a str,
}

/// Parse a mail manifest key. The key may include a bucket prefix.
///
/// The manifest segment is the one in front of `{account}/{mailbox}/{seq file}`.
/// An earlier `manifests` segment inside the prefix is not that segment.
#[must_use]
pub fn parse_manifest_key(key: &str) -> Option<ManifestKey<'_>> {
    let (head, file) = key.rsplit_once('/')?;
    let (head, mailbox) = head.rsplit_once('/')?;
    let (head, account) = head.rsplit_once('/')?;
    let tree = head.rsplit_once('/').map_or(head, |(_, tree)| tree);
    if tree != "manifests" || account.is_empty() || mailbox.is_empty() {
        return None;
    }
    let seq = parse_seq_file(file)?;
    Some(ManifestKey {
        account,
        mailbox,
        seq: seq.seq,
        hash16: seq.hash16,
    })
}

/// `true` only for a mail manifest key. Prune may delete that key and no other key.
#[must_use]
pub fn may_prune(key: &str) -> bool {
    parse_manifest_key(key).is_some()
}

/// `true` when `key` is under `prefix`.
#[must_use]
pub fn under_prefix(prefix: &str, key: &str) -> bool {
    if prefix.is_empty() {
        return true;
    }
    let Some(rest) = key.strip_prefix(prefix) else {
        return false;
    };
    rest.is_empty() || rest.starts_with('/')
}

fn is_token(id: &str) -> bool {
    let bytes = id.as_bytes();
    (1..=128).contains(&bytes.len())
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
}

/// `x` plus an even run of lowercase hex, including bare `x` for the empty id.
fn is_encoded_form(id: &str) -> bool {
    let Some(rest) = id.strip_prefix('x') else {
        return false;
    };
    rest.len() % 2 == 0 && is_hex(rest)
}

fn is_hex(text: &str) -> bool {
    text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{hash16, may_prune, parse_manifest_key, path_id, sha256_hex};

    #[test]
    fn path_id_keeps_a_token_and_encodes_the_rest() {
        assert_eq!(path_id("acct"), "acct");
        assert_eq!(path_id("box_1-A"), "box_1-A");
        assert_eq!(path_id(""), "x");
        assert_eq!(path_id("a b"), "x612062");
        assert_eq!(path_id("ü"), "xc3bc");
        assert_eq!(path_id(&"a".repeat(128)), "a".repeat(128));
        assert_eq!(path_id(&"a".repeat(129)), format!("x{}", "61".repeat(129)));
    }

    #[test]
    fn sha256_matches_the_hello_vector() {
        let hex = sha256_hex(b"hello");
        assert_eq!(
            hex,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        assert_eq!(hash16(b"hello"), "2cf24dba5fb0a30e");
    }

    #[test]
    fn may_prune_is_only_a_mail_manifest() {
        let mail = "manifests/acct/box/00000000000000000001-0123456789abcdef.json";
        assert!(may_prune(mail));
        assert!(parse_manifest_key(mail).is_some());
        assert!(!may_prune(
            "blobs/sha256/2c/2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        ));
        assert!(!may_prune("pointers/acct/box"));
        assert!(!may_prune("admin/acct/box/prune.json"));
        assert!(!may_prune(
            "mailboxes/acct/snapshots/00000000000000000001-0123456789abcdef.json"
        ));
        assert!(!may_prune(
            "contacts/acct/snapshots/00000000000000000001-0123456789abcdef.json"
        ));
        assert!(!may_prune("state/acct/pull.json"));
    }

    #[test]
    fn path_id_gives_each_id_its_own_key() {
        assert_eq!(path_id("a/b"), "x612f62");
        assert_ne!(path_id("a/b"), path_id("x612f62"));
        assert_ne!(path_id(""), path_id("x"));
        let ids = [
            "",
            "x",
            "a/b",
            "x612f62",
            "a b",
            "x612062",
            "blobs",
            "mailboxes",
            "contacts",
        ];
        let mut seen = std::collections::BTreeSet::new();
        for id in ids {
            assert!(seen.insert(path_id(id)), "{id}");
        }
    }

    #[test]
    fn parse_manifest_key_uses_the_last_manifests_segment() {
        let file = "00000000000000000001-0123456789abcdef.json";
        let key = format!("root/manifests/extra/manifests/acct/box/{file}");
        let parsed = parse_manifest_key(&key).unwrap();
        assert_eq!(parsed.account, "acct");
        assert_eq!(parsed.mailbox, "box");
        assert_eq!(parsed.seq, 1);
        assert_eq!(parsed.hash16, "0123456789abcdef");
        assert!(parse_manifest_key("manifests/acct/box/not-a-seq.json").is_none());
        assert!(parse_manifest_key(&format!("manifests/acct/box/{file}/extra")).is_none());
        assert!(parse_manifest_key(&format!("manifests//box/{file}")).is_none());
    }

    #[test]
    fn may_prune_allows_a_legal_manifest_whose_path_contains_a_tree_word() {
        let file = "00000000000000000001-0123456789abcdef.json";
        assert!(may_prune(&format!("manifests/blobs/box/{file}")));
        assert!(may_prune(&format!("manifests/acct/pointers/{file}")));
        assert!(may_prune(&format!(
            "tenant/blobs/root/manifests/acct/box/{file}"
        )));
        assert!(may_prune(&format!(
            "root/manifests/extra/manifests/blobs/box/{file}"
        )));
        assert!(!may_prune(
            "blobs/sha256/2c/2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        ));
        assert!(!may_prune("pointers/blobs/box"));
        assert!(!may_prune("admin/blobs/box/prune.json"));
        assert!(!may_prune(&format!("mailboxes/blobs/snapshots/{file}")));
        assert!(!may_prune(&format!("contacts/mailboxes/snapshots/{file}")));
        assert!(!may_prune("state/blobs/pull.json"));
    }
}
