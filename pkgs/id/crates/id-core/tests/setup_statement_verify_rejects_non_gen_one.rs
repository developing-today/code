#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, RecoverySet, SECONDS_PER_DAY, SetupCheckFailure, SetupStatement,
    verify_setup,
};

#[test]
fn verify_setup_rejects_generation_two_recovery_set() {
    let key = SigningKey::from_bytes(&[61u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 70; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_006).unwrap();

    let mut set = RecoverySet::genesis(id, &codes, day);
    set.set_generation = 2;
    let stmt = SetupStatement::genesis(CustodyVariant::DReady, &set, day)
        .unwrap()
        .sign(&key)
        .unwrap();
    let signed_set = set.sign(&key).unwrap();

    assert_eq!(
        verify_setup(&stmt, &signed_set),
        Err(SetupCheckFailure::NotFirstGeneration)
    );
}
