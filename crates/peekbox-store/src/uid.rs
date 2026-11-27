//! FNV-1a 32-bit wire uids. The high bit is set.

use std::collections::BTreeSet;

use crate::error::Error;

const OFFSET: u32 = 2_166_136_261;
const PRIME: u32 = 16_777_619;

/// Synth uid for `jmap_id`. A taken uid retries with one, two, then three trailing NULs.
///
/// # Errors
///
/// Returns [`Error`] with kind `UidCollision` when all four hashes are already used.
pub fn synth_uid(jmap_id: &str, taken: &BTreeSet<u32>) -> Result<u32, Error> {
    let base = jmap_id.as_bytes();
    for extra in 0..4 {
        let mut bytes = Vec::with_capacity(base.len() + extra);
        bytes.extend_from_slice(base);
        bytes.extend(std::iter::repeat_n(0, extra));
        let uid = fnv1a(&bytes) | 0x8000_0000;
        if !taken.contains(&uid) {
            return Ok(uid);
        }
    }
    Err(Error::uid_collision())
}

fn fnv1a(bytes: &[u8]) -> u32 {
    let mut hash = OFFSET;
    for byte in bytes {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::synth_uid;
    use crate::error::ErrorKind;

    #[test]
    fn fnv_vectors_and_retries() {
        assert_eq!(synth_uid("A", &BTreeSet::new()).unwrap(), 3_289_118_412);
        assert_eq!(synth_uid("B", &BTreeSet::new()).unwrap(), 3_339_451_269);
        assert!(synth_uid("A", &BTreeSet::new()).unwrap() >= 0x8000_0000);

        let mut taken = BTreeSet::from([3_289_118_412]);
        assert_eq!(synth_uid("A", &taken).unwrap(), 3_939_861_284);
        taken.insert(3_939_861_284);
        assert_eq!(synth_uid("A", &taken).unwrap(), 3_525_145_004);
        taken.insert(3_525_145_004);
        assert_eq!(synth_uid("A", &taken).unwrap(), 4_032_426_436);
        taken.insert(4_032_426_436);
        assert_eq!(
            synth_uid("A", &taken).unwrap_err().kind(),
            ErrorKind::UidCollision
        );
    }
}
