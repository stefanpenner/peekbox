//! Bijection between sequence numbers and wire uids.

/// `uids[seq - 1]` when `seq` is in `1..=len`.
#[must_use]
pub fn uid_of(uids: &[u32], seq: u32) -> Option<u32> {
    if seq == 0 {
        return None;
    }
    let index = usize::try_from(seq.checked_sub(1)?).ok()?;
    uids.get(index).copied()
}

/// One-based index of `uid` when `uids` is sorted and unique.
#[must_use]
pub fn seq_of(uids: &[u32], uid: u32) -> Option<u32> {
    let index = uids.binary_search(&uid).ok()?;
    u32::try_from(index.checked_add(1)?).ok()
}

#[cfg(test)]
mod tests {
    use super::{seq_of, uid_of};

    #[test]
    fn bijection_vector() {
        let uids = [1, 5, 9];
        assert_eq!(uid_of(&uids, 1), Some(1));
        assert_eq!(uid_of(&uids, 2), Some(5));
        assert_eq!(uid_of(&uids, 3), Some(9));
        assert_eq!(uid_of(&uids, 0), None);
        assert_eq!(uid_of(&uids, 4), None);
        assert_eq!(seq_of(&uids, 5), Some(2));
        assert_eq!(seq_of(&uids, 2), None);
    }
}
