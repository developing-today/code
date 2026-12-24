#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::recovery_codes::{RecoveryCode, RecoverySeed, RecoverySlot};

#[test]
fn code_matches_only_its_own_slot_and_identity_commitment() {
    let id_a = [0x44u8; 32];
    let id_b = [0x55u8; 32];
    let s2 = RecoverySlot::new(2).unwrap();
    let s3 = RecoverySlot::new(3).unwrap();

    let seed = RecoverySeed::from_entropy([0x77u8; 13]);
    let code = seed.to_code();
    let commitment = seed.commitment(&id_a, s2);

    assert!(code.matches(&id_a, s2, &commitment));

    // Reparsed from printed form with spaces/lowercase still matches.
    let reparsed = RecoveryCode::parse(&code.printed().to_lowercase()).unwrap();
    assert!(reparsed.matches(&id_a, s2, &commitment));

    // Wrong slot or wrong identity fails.
    assert!(!code.matches(&id_a, s3, &commitment));
    assert!(!code.matches(&id_b, s2, &commitment));

    // Different seed's code fails.
    let other_code = RecoverySeed::from_entropy([0x88u8; 13]).to_code();
    assert!(!other_code.matches(&id_a, s2, &commitment));
}
