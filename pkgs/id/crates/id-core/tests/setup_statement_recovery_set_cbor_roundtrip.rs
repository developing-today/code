#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, RECOVERY_SET_DOMAIN, RecoverySet, SECONDS_PER_DAY, SetupError,
};

#[test]
fn recovery_set_cbor_round_trips_and_enforces_identity_key() {
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let other = SigningKey::from_bytes(&[8u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 1; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_000).unwrap();

    let set = RecoverySet::genesis(id, &codes, day);
    let cbor = set.canonical_bytes().unwrap();
    let decoded = RecoverySet::from_canonical_bytes(&cbor).unwrap();
    assert_eq!(decoded, set);
    assert_eq!(decoded.hash().unwrap(), set.hash().unwrap());

    let msg = set.signing_bytes().unwrap();
    assert!(msg.starts_with(RECOVERY_SET_DOMAIN));
    assert_eq!(&msg[RECOVERY_SET_DOMAIN.len()..], cbor.as_slice());

    assert_eq!(set.clone().sign(&other), Err(SetupError::WrongKey));
    let signed = set.sign(&key).unwrap();
    assert!(signed.signature_verifies());
}
