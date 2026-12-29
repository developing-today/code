#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{RECOVERY_CODE_LEN, RecoverySeed};

#[test]
fn seed_clears_top_four_bits_and_roundtrips_through_code() {
    let raw = [0xFFu8; 13];
    let seed = RecoverySeed::from_entropy(raw);
    assert_eq!(seed.as_bytes()[0], 0x0F);
    assert_eq!(&seed.as_bytes()[1..], &[0xFFu8; 12]);

    let code = seed.to_code();
    assert_eq!(code.canonical().len(), RECOVERY_CODE_LEN);
    assert_eq!(code.canonical(), "ZZZZZZZZZZZZZZZZZZZZ");

    let back = RecoverySeed::from_code(&code);
    assert_eq!(back.as_bytes(), seed.as_bytes());
    assert_eq!(code.seed().as_bytes(), seed.as_bytes());

    let zeros = RecoverySeed::from_entropy([0xF0u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(zeros.as_bytes(), &[0u8; 13]);
    assert_eq!(zeros.to_code().canonical(), "00000000000000000000");
}
