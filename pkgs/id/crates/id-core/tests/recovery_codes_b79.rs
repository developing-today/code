#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::recovery_codes::{
    GeneratedRecoveryCodes, RECOVERY_CODE_LEN, RECOVERY_SEED_LEN, RECOVERY_SLOT_COUNT,
    RecoveryCode, RecoveryCodeError, RecoverySeed, RecoverySlot,
};

#[test]
fn recovery_slots_and_deterministic_code_commitments() {
    assert_eq!(RecoverySlot::all().count(), RECOVERY_SLOT_COUNT);
    assert_eq!(
        RecoverySlot::new(u8::try_from(RECOVERY_SLOT_COUNT).unwrap()),
        Err(RecoveryCodeError::SlotOutOfRange(
            u8::try_from(RECOVERY_SLOT_COUNT).unwrap()
        ))
    );

    let identity = [0x42u8; 32];
    let mut entropies = [[0u8; RECOVERY_SEED_LEN]; RECOVERY_SLOT_COUNT];
    for (i, slot) in entropies.iter_mut().enumerate() {
        slot[0] = u8::try_from(i).unwrap() + 1;
    }

    let generated = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        entropies[usize::from(slot.index())]
    });
    let slot0 = RecoverySlot::new(0).unwrap();
    assert_ne!(slot0.label(), "");

    let code0 = generated.code(slot0);
    assert_eq!(code0.canonical().len(), RECOVERY_CODE_LEN);

    let reparsed = RecoveryCode::parse(code0.printed().as_str()).unwrap();
    assert_eq!(&reparsed, code0);
    assert!(reparsed.matches(&identity, slot0, &generated.commitments()[0]));
    assert!(!reparsed.matches(&identity, slot0, &generated.commitments()[1]));

    let seed = RecoverySeed::from_code(code0);
    assert_eq!(seed.to_code(), *code0);
    assert_eq!(
        seed.commitment(&identity, slot0),
        generated.commitments()[0]
    );
}

#[test]
fn rejects_wrong_length_recovery_code() {
    assert!(matches!(
        RecoveryCode::parse("SHORT"),
        Err(RecoveryCodeError::WrongLength { .. })
    ));
}
