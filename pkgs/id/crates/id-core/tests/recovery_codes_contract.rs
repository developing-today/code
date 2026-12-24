#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs
)]

use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RECOVERY_SEED_LEN, RECOVERY_SLOT_COUNT,
    RecoveryCode, RecoverySlot,
};

#[test]
fn recovery_slot_bounds_and_labels() {
    assert_eq!(RECOVERY_SLOT_COUNT, 10);
    assert_eq!(RECOVERY_CODE_LEN, 20);
    assert_eq!(RECOVERY_SEED_LEN, 13);

    assert_eq!(RecoverySlot::all().count(), RECOVERY_SLOT_COUNT);
    assert!(RecoverySlot::new(0).is_ok());
    assert!(RecoverySlot::new(9).is_ok());
    assert!(RecoverySlot::new(10).is_err());
    assert_eq!(RecoverySlot::new(0).expect("slot 0").index(), 0);
}

#[test]
fn recovery_codes_deterministic_generation_parse_and_commitment_match() {
    let identity = [0xABu8; 32];
    let entropies = [[0x11u8; RECOVERY_SEED_LEN]; RECOVERY_SLOT_COUNT];

    let generated =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| entropies[usize::from(slot.index())]);
    let slot0 = RecoverySlot::new(0).expect("slot 0");
    let code = generated.code(slot0);

    assert_eq!(code.canonical().len(), RECOVERY_CODE_LEN);
    let parsed = RecoveryCode::parse(&code.printed()).expect("parse printed code");
    assert_eq!(&parsed, code);

    let expected_commitment = generated.commitments()[0];
    assert!(parsed.matches(&identity, slot0, &expected_commitment));

    let slot1 = RecoverySlot::new(1).expect("slot 1");
    assert!(!parsed.matches(&identity, slot1, &expected_commitment));
}
