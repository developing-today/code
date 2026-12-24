#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, RecoverySet, SECONDS_PER_DAY, SetupCheckFailure,
    verify_setup,
};

#[test]
fn verify_setup_rejects_mismatched_set_and_corrupted_set_signature() {
    let key = SigningKey::from_bytes(&[51u8; 32]);
    let id = key.verifying_key().to_bytes();
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_005).unwrap();
    let codes_a =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 50; RECOVERY_SEED_LEN]);
    let codes_b =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 60; RECOVERY_SEED_LEN]);

    let artefacts = GenesisArtefacts::sign(&key, CustodyVariant::C, &codes_a, day).unwrap();
    let other_set = RecoverySet::genesis(id, &codes_b, day).sign(&key).unwrap();
    assert_eq!(
        verify_setup(&artefacts.setup, &other_set),
        Err(SetupCheckFailure::RecoverySetMismatch)
    );

    let mut bad_sig_set = artefacts.recovery_set.clone();
    bad_sig_set.signature[0] ^= 0x80;
    assert_eq!(
        verify_setup(&artefacts.setup, &bad_sig_set),
        Err(SetupCheckFailure::BadRecoverySetSignature)
    );
}
