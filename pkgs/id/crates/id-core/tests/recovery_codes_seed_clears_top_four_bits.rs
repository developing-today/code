//! Integration oracle verifying that `RecoverySeed::from_entropy` masks
//! `bytes[0] &= 0x0f` so every seed holds exactly 100 bits.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RECOVERY_SEED_LEN, RecoverySeed};

#[test]
fn from_entropy_clears_high_nibble_of_first_byte() {
    assert_eq!(RECOVERY_SEED_LEN, 13);
    let seed = RecoverySeed::from_entropy([0xff_u8; RECOVERY_SEED_LEN]);
    let bytes = seed.as_bytes();
    assert_eq!(bytes[0], 0x0f);
    assert_eq!(&bytes[1..], &[0xff_u8; 12]);
}
