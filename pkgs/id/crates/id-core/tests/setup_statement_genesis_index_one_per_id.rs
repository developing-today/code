#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::{GeneratedRecoveryCodes, RECOVERY_SEED_LEN};
use id_core::setup_statement::{
    AdvisoryDay, CustodyVariant, GenesisArtefacts, GenesisIndex, GenesisRejection, SECONDS_PER_DAY,
    SetupCheckFailure,
};

#[test]
fn genesis_index_allows_idempotent_replay_and_refuses_second_genesis() {
    let key = SigningKey::from_bytes(&[71u8; 32]);
    let id = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&id, |slot| [slot.index() + 80; RECOVERY_SEED_LEN]);
    let day1 = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_007).unwrap();
    let day2 = AdvisoryDay::from_published(SECONDS_PER_DAY * 20_008).unwrap();

    let g1 = GenesisArtefacts::sign(&key, CustodyVariant::B, &codes, day1).unwrap();
    let g2 = GenesisArtefacts::sign(&key, CustodyVariant::B, &codes, day2).unwrap();
    assert_ne!(g1.setup.setup_hash, g2.setup.setup_hash);

    let mut index = GenesisIndex::new();
    assert_eq!(index.genesis_of(&id), None);

    let v1 = index.admit(&g1.setup, &g1.recovery_set).unwrap();
    assert_eq!(index.genesis_of(&id), Some(v1.setup_hash));

    // Re-admitting the same genesis is idempotent
    assert_eq!(index.admit(&g1.setup, &g1.recovery_set), Ok(v1));

    // A second distinct genesis for the same identity is refused
    assert_eq!(
        index.admit(&g2.setup, &g2.recovery_set),
        Err(GenesisRejection::SecondGenesis {
            existing: v1.setup_hash,
        })
    );

    // Invalid setup is refused with GenesisRejection::Invalid
    let mut bad = g1.setup.clone();
    bad.signature[0] ^= 0xFF;
    assert_eq!(
        index.admit(&bad, &g1.recovery_set),
        Err(GenesisRejection::Invalid(
            SetupCheckFailure::BadSetupSignature
        ))
    );
}
