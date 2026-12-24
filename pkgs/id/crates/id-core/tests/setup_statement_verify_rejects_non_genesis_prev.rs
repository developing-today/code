#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, RecoverySet, SECONDS_PER_DAY, SetupCheckFailure, SetupStatement,
    verify_setup,
};

#[test]
fn verify_setup_rejects_non_null_prev() {
    let key = SigningKey::from_bytes(&[41u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 40; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_004).unwrap();

    let set = RecoverySet::genesis(id, &codes, day);
    let mut stmt = SetupStatement::genesis(CustodyVariant::B, &set, day).unwrap();
    stmt.prev = Some([0xAA; 32]);
    let signed_stmt = stmt.sign(&key).unwrap();
    let signed_set = set.sign(&key).unwrap();

    assert_eq!(
        verify_setup(&signed_stmt, &signed_set),
        Err(SetupCheckFailure::NotGenesis)
    );
}
