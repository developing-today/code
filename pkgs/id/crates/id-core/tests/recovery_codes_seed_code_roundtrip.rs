//! Integration oracle verifying that `RecoverySeed::to_code`, `RecoveryCode::seed`,
//! `canonical`, and `printed` round-trip 100-bit seeds losslessly.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{RECOVERY_CODE_LEN, RECOVERY_SEED_LEN, RecoverySeed};

#[test]
fn seed_and_code_round_trip_with_canonical_and_printed_formats() {
    let raw = [
        0xab, 0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0, 0x11, 0x22, 0x33, 0x44,
    ];
    let seed = RecoverySeed::from_entropy(raw);
    let code = seed.to_code();
    assert_eq!(code.canonical().len(), RECOVERY_CODE_LEN);

    let printed = code.printed();
    assert_eq!(printed.len(), RECOVERY_CODE_LEN + 4);
    assert_eq!(printed.split('-').count(), 5);
    assert!(printed.split('-').all(|g| g.len() == 4));

    let recovered = code.seed();
    assert_eq!(recovered.as_bytes(), seed.as_bytes());
    assert_eq!(recovered.as_bytes().len(), RECOVERY_SEED_LEN);
}
