#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, RecoverySet, SECONDS_PER_DAY, SetupError, SetupStatement,
};

#[test]
fn setup_statement_cbor_round_trips_and_enforces_identity_key() {
    let key = SigningKey::from_bytes(&[12u8; 32]);
    let wrong = SigningKey::from_bytes(&[13u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 10; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_001).unwrap();

    let set = RecoverySet::genesis(id, &codes, day);
    let stmt = SetupStatement::genesis(CustodyVariant::B, &set, day).unwrap();
    assert_eq!(stmt.prev, None);
    assert_eq!(stmt.recovery_set, set.hash().unwrap());

    let cbor = stmt.canonical_bytes().unwrap();
    let decoded = SetupStatement::from_canonical_bytes(&cbor).unwrap();
    assert_eq!(decoded, stmt);
    assert_eq!(decoded.setup_hash().unwrap(), stmt.setup_hash().unwrap());

    assert_eq!(stmt.clone().sign(&wrong), Err(SetupError::WrongKey));
    let signed = stmt.sign(&key).unwrap();
    assert_eq!(signed.setup_hash, decoded.setup_hash().unwrap());
}
