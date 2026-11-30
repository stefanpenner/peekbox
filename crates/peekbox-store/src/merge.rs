//! Merge incoming mail onto a manifest. No entry is removed.

use crate::error::Error;
use crate::keywords::map_keywords;
use crate::manifest::{valid_date, valid_flag, valid_jmap_id, Entry, Manifest};

/// One incoming change. A repeated `jmap_id` keeps the stored blob and size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incoming {
    /// Stable message id.
    pub jmap_id: String,
    /// Lowercase SHA-256 hex.
    pub blob: String,
    /// Flags. Stored in raw byte order.
    pub flags: Vec<String>,
    /// UTC internal date.
    pub internaldate: String,
    /// Declared blob length.
    pub size: u64,
}

/// Apply `incoming` in order onto `prev`.
///
/// # Errors
///
/// Returns invalid for a bad flag, a bad date, an empty id, a bad blob, or a duplicate incoming id.
pub fn merge(prev: &Manifest, incoming: &[Incoming]) -> Result<Manifest, Error> {
    let mut seen = std::collections::BTreeSet::new();
    let mut entries = prev.entries.clone();
    let mut uidnext = prev.uidnext;
    for change in incoming {
        if !seen.insert(change.jmap_id.clone()) {
            return Err(Error::invalid("duplicate jmap_id"));
        }
        if !valid_jmap_id(&change.jmap_id) {
            return Err(Error::invalid("jmap_id"));
        }
        if !crate::manifest::is_hex64(&change.blob) {
            return Err(Error::invalid("blob"));
        }
        if !valid_date(&change.internaldate) {
            return Err(Error::invalid("internaldate"));
        }
        let flags = normalize_flags(&change.flags)?;
        if let Some(entry) = entries
            .iter_mut()
            .find(|entry| entry.jmap_id == change.jmap_id)
        {
            entry.flags = flags;
            entry.internaldate.clone_from(&change.internaldate);
            continue;
        }
        let uid = uidnext;
        uidnext = uidnext
            .checked_add(1)
            .ok_or_else(|| Error::invalid("uidnext"))?;
        entries.push(Entry {
            uid,
            blob: change.blob.clone(),
            flags,
            internaldate: change.internaldate.clone(),
            size: change.size,
            jmap_id: change.jmap_id.clone(),
        });
    }
    entries.sort_by_key(|entry| entry.uid);
    Ok(Manifest {
        v: prev.v,
        seq: prev.seq,
        parent: prev.parent,
        kind: prev.kind,
        account: prev.account.clone(),
        mailbox: prev.mailbox.clone(),
        uidvalidity: prev.uidvalidity,
        uidnext,
        jmap_state: prev.jmap_state.clone(),
        entries,
    })
}

fn normalize_flags(flags: &[String]) -> Result<Vec<String>, Error> {
    let mut out = Vec::with_capacity(flags.len());
    let mut keywords = Vec::new();
    for flag in flags {
        if flag.starts_with('\\') {
            if !valid_flag(flag) {
                return Err(Error::invalid("flag"));
            }
            out.push(flag.clone());
        } else {
            keywords.push(flag.clone());
        }
    }

    let mapped = map_keywords(&keywords);
    out.extend(mapped.flags);

    out.sort_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
    if out.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(Error::invalid("duplicate flag"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{merge, Incoming};
    use crate::error::ErrorKind;
    use crate::manifest::{Entry, JmapState, Kind, Manifest};

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    const WORLD: &str = "486ea46224d1bb4fb680f34f7c9ad96a8f24ec88be73ea8e5a6c65260e9cb8a7";

    fn prev() -> Manifest {
        Manifest {
            v: 1,
            seq: 1,
            parent: 0,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: 1,
            uidnext: 2,
            jmap_state: Some(JmapState::new("s1", "m1", "c1", "a1").unwrap()),
            entries: vec![Entry {
                uid: 1,
                blob: HELLO.to_string(),
                flags: vec!["\\Seen".to_string()],
                internaldate: "2026-11-27T00:00:00Z".to_string(),
                size: 5,
                jmap_id: "A".to_string(),
            }],
        }
    }

    #[test]
    fn merge_vector() {
        let incoming = [
            Incoming {
                jmap_id: "A".to_string(),
                blob: WORLD.to_string(),
                flags: vec!["\\Flagged".to_string()],
                internaldate: "2026-11-27T01:00:00Z".to_string(),
                size: 5,
            },
            Incoming {
                jmap_id: "B".to_string(),
                blob: WORLD.to_string(),
                flags: vec![],
                internaldate: "2026-11-27T02:00:00Z".to_string(),
                size: 5,
            },
        ];
        let got = merge(&prev(), &incoming).unwrap();
        assert_eq!(got.uidvalidity, 1);
        assert_eq!(got.uidnext, 3);
        assert_eq!(got.entries.len(), 2);
        assert_eq!(got.entries[0].uid, 1);
        assert_eq!(got.entries[0].blob, HELLO);
        assert_eq!(got.entries[0].flags, vec!["\\Flagged".to_string()]);
        assert_eq!(got.entries[0].internaldate, "2026-11-27T01:00:00Z");
        assert_eq!(got.entries[0].size, 5);
        assert_eq!(got.entries[1].jmap_id, "B");
        assert_eq!(got.entries[1].uid, 2);
        assert_eq!(got.entries[1].blob, WORLD);
        assert!(got.entries[1].flags.is_empty());
    }

    #[test]
    fn jmap_keywords_become_imap_flags() {
        let incoming = [Incoming {
            jmap_id: "B".to_string(),
            blob: WORLD.to_string(),
            flags: vec![
                "$seen".to_string(),
                "$label1".to_string(),
                "$Forwarded".to_string(),
                "Seen".to_string(),
            ],
            internaldate: "2026-11-27T02:00:00Z".to_string(),
            size: 5,
        }];
        let got = merge(&prev(), &incoming).unwrap();
        assert_eq!(got.uidnext, 3);
        assert_eq!(got.entries[0].uid, 1);
        assert_eq!(got.entries[1].uid, 2);
        assert_eq!(
            got.entries[1].flags,
            vec![
                "$Forwarded".to_string(),
                "$label1".to_string(),
                "Seen".to_string(),
                "\\Seen".to_string(),
            ]
        );
    }

    #[test]
    fn a_dropped_keyword_keeps_uidnext() {
        let incoming = [Incoming {
            jmap_id: "A".to_string(),
            blob: WORLD.to_string(),
            flags: vec!["$flagged".to_string(), "bad flag".to_string()],
            internaldate: "2026-11-27T01:00:00Z".to_string(),
            size: 9,
        }];
        let got = merge(&prev(), &incoming).unwrap();
        assert_eq!(got.uidnext, 2);
        assert_eq!(got.entries.len(), 1);
        assert_eq!(got.entries[0].uid, 1);
        assert_eq!(got.entries[0].flags, vec!["\\Flagged".to_string()]);
        assert_eq!(got.entries[0].size, 5);
    }

    #[test]
    fn a_64_byte_keyword_is_stored() {
        let keyword = "a".repeat(64);
        let incoming = [Incoming {
            jmap_id: "B".to_string(),
            blob: WORLD.to_string(),
            flags: vec![keyword.clone()],
            internaldate: "2026-11-27T02:00:00Z".to_string(),
            size: 5,
        }];
        let got = merge(&prev(), &incoming).unwrap();
        assert_eq!(got.uidnext, 3);
        assert_eq!(got.entries[1].uid, 2);
        assert_eq!(got.entries[1].flags, vec![keyword]);
    }

    #[test]
    fn bad_incoming_is_an_error() {
        let mut bad = Incoming {
            jmap_id: String::new(),
            blob: WORLD.to_string(),
            flags: vec![],
            internaldate: "2026-11-27T02:00:00Z".to_string(),
            size: 5,
        };
        assert!(merge(&prev(), &[bad.clone()]).is_err());
        bad.jmap_id = "C".to_string();
        bad.blob = "abcd".to_string();
        assert!(merge(&prev(), &[bad.clone()]).is_err());
        bad.blob = WORLD.to_string();
        bad.internaldate = "yesterday".to_string();
        assert!(merge(&prev(), &[bad.clone()]).is_err());
        bad.internaldate = "2026-11-27T02:00:00Z".to_string();
        bad.flags = vec!["\\Recent".to_string()];
        assert!(merge(&prev(), &[bad]).is_err());
    }

    fn u32_value(value: &serde_json::Value) -> u32 {
        u32::try_from(value.as_u64().expect("number")).expect("u32")
    }

    fn string_at(value: &serde_json::Value, key: &str) -> String {
        value[key].as_str().expect(key).to_string()
    }

    fn strings(value: &serde_json::Value) -> Vec<String> {
        value
            .as_array()
            .expect("strings")
            .iter()
            .map(|item| item.as_str().expect("string").to_string())
            .collect()
    }

    fn entry_from(value: &serde_json::Value) -> Entry {
        Entry {
            uid: u32_value(&value["uid"]),
            blob: string_at(value, "blob"),
            flags: strings(&value["flags"]),
            internaldate: string_at(value, "internaldate"),
            size: value["size"].as_u64().expect("size"),
            jmap_id: string_at(value, "jmap_id"),
        }
    }

    fn incoming_from(value: &serde_json::Value) -> Incoming {
        Incoming {
            jmap_id: string_at(value, "jmap_id"),
            blob: string_at(value, "blob"),
            flags: strings(&value["flags"]),
            internaldate: string_at(value, "internaldate"),
            size: value["size"].as_u64().expect("size"),
        }
    }

    fn manifest_from(value: &serde_json::Value) -> Manifest {
        Manifest {
            v: 1,
            seq: 1,
            parent: 0,
            kind: Kind::Snapshot,
            account: "acct".to_string(),
            mailbox: "box".to_string(),
            uidvalidity: u32_value(&value["uidvalidity"]),
            uidnext: u32_value(&value["uidnext"]),
            jmap_state: Some(JmapState::new("s1", "m1", "c1", "a1").expect("state")),
            entries: value["entries"]
                .as_array()
                .expect("entries")
                .iter()
                .map(entry_from)
                .collect(),
        }
    }

    fn assert_named_result(got: &Manifest, expect: &serde_json::Value) {
        assert_eq!(got.uidvalidity, u32_value(&expect["uidvalidity"]));
        assert_eq!(got.uidnext, u32_value(&expect["uidnext"]));
        let entries = expect["entries"].as_array().expect("entries");
        assert_eq!(got.entries.len(), entries.len());
        for (got_entry, expect_entry) in got.entries.iter().zip(entries) {
            assert_eq!(got_entry.uid, u32_value(&expect_entry["uid"]));
            assert_eq!(got_entry.jmap_id, string_at(expect_entry, "jmap_id"));
            assert_eq!(got_entry.blob, string_at(expect_entry, "blob"));
            assert_eq!(got_entry.flags, strings(&expect_entry["flags"]));
            assert_eq!(
                got_entry.internaldate,
                string_at(expect_entry, "internaldate")
            );
            assert_eq!(got_entry.size, expect_entry["size"].as_u64().expect("size"));
        }
    }

    #[test]
    fn merge_json() {
        let file: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../spec/vectors/merge.json"
        )))
        .expect("merge json");
        let prev = manifest_from(&file["prev"]);
        let incoming: Vec<Incoming> = file["incoming"]
            .as_array()
            .expect("incoming")
            .iter()
            .map(incoming_from)
            .collect();
        let got = merge(&prev, &incoming).expect("merge");
        assert_named_result(&got, &file["result"]);

        let mut bad = incoming_from(&file["incoming"][0]);
        bad.flags = vec![string_at(&file["recent_flag"], "flag")];
        let err = merge(&prev, &[bad]).expect_err("recent flag");
        assert_eq!(file["recent_flag"]["error"].as_str(), Some("badFlag"));
        assert_eq!(err.kind(), ErrorKind::Invalid);
    }
}
