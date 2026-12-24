#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, SECONDS_PER_DAY, VerifiedSetup, verify_setup,
};

#[test]
fn genesis_artefacts_verify_for_every_custody_variant() {
    let key = SigningKey::from_bytes(&[21u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 20; RECOVERY_SEED_LEN]);
    let day = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_002).unwrap();

    for variant in [
        CustodyVariant::A,
        CustodyVariant::B,
        CustodyVariant::C,
        CustodyVariant::DReady,
    ] {
        let artefacts = GenesisArtefacts::sign(&key, variant, &codes, day).unwrap();
        let verified = verify_setup(&artefacts.setup, &artefacts.recovery_set).unwrap();
        assert_eq!(
            verified,
            VerifiedSetup {
                identity: id,
                setup_hash: artefacts.setup.setup_hash,
            }
        );
    }
}
