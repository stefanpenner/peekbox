//! JMAP keywords become IMAP flags.

/// IMAP flags kept from keywords, plus the drop count.
#[derive(Clone, Debug, PartialEq, Eq)]
#[must_use]
pub struct MappedKeywords {
    /// Flags and keywords to store. The order is the input order.
    pub flags: Vec<String>,
    /// How many keywords were dropped.
    pub dropped: usize,
}

/// Map JMAP keywords onto IMAP flags.
///
/// `$seen` becomes `\Seen`. `$flagged` becomes `\Flagged`.
/// `$answered` becomes `\Answered`. `$draft` becomes `\Draft`.
/// A keyword `Seen` stays `Seen`.
/// A valid IMAP atom of at most 64 bytes stays.
/// The result counts every keyword that was dropped.
pub fn map_keywords(keywords: &[String]) -> MappedKeywords {
    let mut flags = Vec::with_capacity(keywords.len());
    let mut dropped = 0;
    for keyword in keywords {
        if let Some(flag) = stored_flag(keyword) {
            flags.push(flag);
        } else {
            dropped += 1;
        }
    }
    MappedKeywords { flags, dropped }
}

fn stored_flag(keyword: &str) -> Option<String> {
    if let Some(flag) = system_flag(keyword) {
        return Some(flag.to_string());
    }
    if keep_keyword(keyword) {
        return Some(keyword.to_string());
    }
    None
}

fn system_flag(keyword: &str) -> Option<&'static str> {
    match keyword {
        "$seen" => Some("\\Seen"),
        "$flagged" => Some("\\Flagged"),
        "$answered" => Some("\\Answered"),
        "$draft" => Some("\\Draft"),
        _ => None,
    }
}

fn keep_keyword(keyword: &str) -> bool {
    let bytes = keyword.as_bytes();
    (1..=64).contains(&bytes.len()) && bytes.iter().all(|byte| is_atom_char(*byte))
}

/// `ATOM-CHAR` is `%x21-7E` except the IMAP atom-specials.
fn is_atom_char(byte: u8) -> bool {
    matches!(byte, 0x21..=0x7e)
        && !matches!(byte, b'(' | b')' | b'{' | b'%' | b'*' | b'"' | b'\\' | b']')
}

#[cfg(test)]
mod tests {
    use super::map_keywords;

    fn listed(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_string()).collect()
    }

    #[test]
    fn system_keywords_become_imap_flags() {
        let got = map_keywords(&listed(&["$seen", "$flagged", "$answered", "$draft"]));
        assert_eq!(
            got.flags,
            listed(&[r"\Seen", r"\Flagged", r"\Answered", r"\Draft"])
        );
        assert_eq!(got.dropped, 0);
    }

    #[test]
    fn label_and_forwarded_stay() {
        let got = map_keywords(&listed(&["$label1", "$Forwarded", "$deleted", "$recent"]));
        assert_eq!(
            got.flags,
            listed(&["$label1", "$Forwarded", "$deleted", "$recent"])
        );
        assert_eq!(got.dropped, 0);
    }

    #[test]
    fn bare_seen_is_not_the_seen_flag() {
        let got = map_keywords(&listed(&["Seen", "$Seen", "$SEEN"]));
        assert_eq!(got.flags, listed(&["Seen", "$Seen", "$SEEN"]));
        assert_eq!(got.dropped, 0);
        assert!(!got.flags.iter().any(|flag| flag == r"\Seen"));
    }

    #[test]
    fn an_invalid_keyword_is_dropped_and_counted() {
        let got = map_keywords(&listed(&["$seen", "bad flag", "*", "", "a]b", "é"]));
        assert_eq!(got.flags, listed(&[r"\Seen"]));
        assert_eq!(got.dropped, 5);
    }

    #[test]
    fn a_keyword_of_64_bytes_stays() {
        let keyword = "a".repeat(64);
        let got = map_keywords(&[keyword.clone()]);
        assert_eq!(got.flags, vec![keyword]);
        assert_eq!(got.dropped, 0);
    }

    #[test]
    fn a_keyword_longer_than_64_bytes_is_dropped() {
        let got = map_keywords(&["a".repeat(65)]);
        assert!(got.flags.is_empty());
        assert_eq!(got.dropped, 1);
    }

    #[test]
    fn a_leading_backslash_is_dropped() {
        let got = map_keywords(&listed(&[r"\Seen", r"\Draft"]));
        assert!(got.flags.is_empty());
        assert_eq!(got.dropped, 2);
    }

    #[test]
    fn plus_stays_because_it_is_an_imap_atom() {
        let got = map_keywords(&listed(&["a+b"]));
        assert_eq!(got.flags, listed(&["a+b"]));
        assert_eq!(got.dropped, 0);
    }
}
