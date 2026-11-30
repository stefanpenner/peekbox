//! FNV-1a 32-bit hash. The wire uid is the stored uid, not this hash.

use std::collections::BTreeSet;

use crate::error::Error;

const OFFSET: u32 = 2_166_136_261;
const PRIME: u32 = 16_777_619;

/// Hash `jmap_id`. This is not the wire uid.
///
/// # Errors
///
/// Returns [`Error`] with kind `UidCollision` when `taken` already holds the hash.
pub fn synth_uid(jmap_id: &str, taken: &BTreeSet<u32>) -> Result<u32, Error> {
    let uid = fnv1a(jmap_id.as_bytes()) | 0x8000_0000;
    if taken.contains(&uid) {
        return Err(Error::uid_collision());
    }
    Ok(uid)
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
    fn fnv_vector_has_no_retry() {
        assert_eq!(synth_uid("A", &BTreeSet::new()).unwrap(), 3_289_118_412);
        assert_eq!(synth_uid("B", &BTreeSet::new()).unwrap(), 3_339_451_269);
        let taken = BTreeSet::from([3_289_118_412]);
        assert_eq!(
            synth_uid("A", &taken).unwrap_err().kind(),
            ErrorKind::UidCollision
        );
    }
}
