#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, SECONDS_PER_DAY, SetupCheckFailure, verify_setup,
};

#[test]
fn verify_setup_rejects_tampered_hash_and_signature() {
    let key = SigningKey::from_bytes(&[31u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 30; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_003).unwrap();
    let artefacts = GenesisArtefacts::sign(&key, CustodyVariant::B, &codes, day).unwrap();

    let mut bad_hash = artefacts.setup.clone();
    bad_hash.setup_hash[0] ^= 0xFF;
    assert_eq!(
        verify_setup(&bad_hash, &artefacts.recovery_set),
        Err(SetupCheckFailure::SetupHashMismatch)
    );

    let mut bad_sig = artefacts.setup.clone();
    bad_sig.signature[0] ^= 0x01;
    assert_eq!(
        verify_setup(&bad_sig, &artefacts.recovery_set),
        Err(SetupCheckFailure::BadSetupSignature)
    );
}
