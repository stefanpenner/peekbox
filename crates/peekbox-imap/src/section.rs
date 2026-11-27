//! Partial body slice.

/// Return the partial body.
///
/// `start` is the first octet. A missing count runs through the end.
/// A start past the end, or a count of zero, is an empty slice.
/// A count past the end stops at the end.
#[must_use]
pub fn slice_partial(body: &[u8], start: usize, count: Option<usize>) -> &[u8] {
    let Some(rest) = body.get(start..) else {
        return &[];
    };
    match count {
        None => rest,
        Some(count) => {
            let end = if count < rest.len() {
                count
            } else {
                rest.len()
            };
            rest.split_at(end).0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::slice_partial;

    #[test]
    fn vectors_match_the_spec() {
        let file: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../spec/vectors/slice.json"
        )))
        .expect("slice json");
        let body = file["body"].as_str().expect("body").as_bytes();
        for case in file["cases"].as_array().expect("cases") {
            let start = usize::try_from(case["start"].as_u64().expect("start")).expect("start");
            let count = case["count"]
                .as_u64()
                .map(|count| usize::try_from(count).expect("count"));
            let expect = case["slice"].as_str().expect("slice").as_bytes();
            assert_eq!(slice_partial(body, start, count), expect);
        }
    }

    #[test]
    fn a_zero_count_or_a_huge_start_is_empty() {
        assert_eq!(slice_partial(b"abcdef", 2, Some(0)), b"");
        assert_eq!(slice_partial(b"abcdef", usize::MAX, Some(1)), b"");
        assert_eq!(slice_partial(b"", 0, None), b"");
    }
}
