#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests for `setup_custody`, `setup_journal`,
//! and `issuer_rotation`.

use std::path::PathBuf;

use ed25519_dalek::SigningKey;
use id_core::setup_ceremony::KeyCustody;
use id_store::issuer_rotation::{
    ISSUER_ROTATION_KIND, IssuerRotation, RotationMode, SUCCESSOR_PROOF_DOMAIN, check_rotation,
    is_rotation_kind, issuer_id, recovery_commitment, references_rotation,
};
use id_store::setup_custody::FileKeyCustody;
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use p2panda_core::Hash;
use proptest::prelude::*;

fn arb_hash() -> impl Strategy<Value = Hash> {
    any::<[u8; 32]>().prop_map(|bytes| Hash::digest(&bytes))
}

/// Current production rotation API takes `p2panda_core::SigningKey`; the custody/genesis
/// APIs in these tests take the ed25519-dalek key. Same secret bytes, converted here.
fn panda(key: &SigningKey) -> p2panda_core::SigningKey {
    p2panda_core::SigningKey::from_bytes(&key.to_bytes())
}

proptest! {
    #[test]
    fn genesis_publisher_record_paths_are_unique_and_hex_encoded(
        dir_name in "[a-z0-9_-]{1,24}",
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
    ) {
        let base = PathBuf::from(&dir_name);
        let pub_dir = DirGenesisPublisher::new(&base);
        prop_assert_eq!(pub_dir.dir(), base.as_path());

        let path_a = pub_dir.record_path(&id_a);
        prop_assert_eq!(
            path_a.extension().and_then(|e| e.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        let id_a_hex = hex::encode(id_a);
        prop_assert_eq!(
            path_a.file_stem().and_then(|s| s.to_str()),
            Some(id_a_hex.as_str())
        );

        let path_b = pub_dir.record_path(&id_b);
        prop_assert_eq!(path_a == path_b, id_a == id_b);
    }

    #[test]
    fn file_key_custody_create_load_destroy_roundtrip(
        secret in any::<[u8; 32]>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let key_path = dir.path().join("native-id.key");
        let mut custody = FileKeyCustody::new(&key_path);
        prop_assert_eq!(custody.path(), key_path.as_path());

        #[cfg(unix)]
        {
            prop_assert!(custody.load().unwrap().is_none(), "assertion failed");
            let key = SigningKey::from_bytes(&secret);
            custody.create(&key).unwrap();
            // Second create must fail rather than overwrite an existing key.
            prop_assert!(custody.create(&key).is_err(), "assertion failed");

            let loaded = custody.load().unwrap().unwrap();
            prop_assert_eq!(loaded.to_bytes(), secret);

            // Destroy is idempotent.
            custody.destroy().unwrap();
            custody.destroy().unwrap();
            prop_assert!(custody.load().unwrap().is_none(), "assertion failed");
        }
    }

    #[test]
    fn issuer_rotation_successor_proof_roundtrip_and_tamper_rejection(
        issuer_seed in any::<[u8; 32]>(),
        successor_seed in any::<[u8; 32]>(),
        currency_id in arb_hash(),
        from_generation in 0u64..=1_000,
        prev_hash in arb_hash(),
        flip_idx in 0usize..64,
    ) {
        let issuer = SigningKey::from_bytes(&issuer_seed);
        let successor = SigningKey::from_bytes(&successor_seed);
        let previous_rotation = if from_generation == 0 {
            None
        } else {
            Some(prev_hash)
        };

        let mut rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&panda(&issuer)),
            currency_id,
            from_generation,
            previous_rotation,
            issuer_id(&panda(&successor)),
            None,
        );
        prop_assert_eq!(rot.to_generation, from_generation + 1);
        prop_assert!(!rot.verify_successor_proof(), "assertion failed");

        rot.prove_successor(&panda(&successor)).unwrap();
        prop_assert!(rot.verify_successor_proof(), "assertion failed");
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_ok(), "assertion failed");
        prop_assert!(check_rotation("not.a.rotation", &rot).is_err(), "assertion failed");

        let mut tampered = rot.clone();
        tampered.successor_proof[flip_idx] ^= 0x80;
        prop_assert!(!tampered.verify_successor_proof(), "assertion failed");
    }

    #[test]
    fn issuer_rotation_u64_max_generation_saturates_and_is_rejected(
        issuer_seed in any::<[u8; 32]>(),
        successor_seed in any::<[u8; 32]>(),
        currency_id in arb_hash(),
        prev_hash in arb_hash(),
    ) {
        let issuer = SigningKey::from_bytes(&issuer_seed);
        let successor = SigningKey::from_bytes(&successor_seed);
        let mut rot = IssuerRotation::unsigned(
            RotationMode::Routine,
            issuer_id(&panda(&issuer)),
            currency_id,
            u64::MAX,
            Some(prev_hash),
            issuer_id(&panda(&successor)),
            None,
        );
        prop_assert_eq!(rot.to_generation, u64::MAX);
        rot.prove_successor(&panda(&successor)).unwrap();
        prop_assert!(check_rotation(ISSUER_ROTATION_KIND, &rot).is_err(), "assertion failed");
    }

    #[test]
    fn recovery_commitment_and_references_rotation_match_contract(
        key_a in any::<[u8; 32]>(),
        key_b in any::<[u8; 32]>(),
        after in prop::collection::vec(arb_hash(), 0..=8),
        target in arb_hash(),
    ) {
        let comm_a = recovery_commitment(&key_a);
        let comm_b = recovery_commitment(&key_b);
        prop_assert_eq!(comm_a, Hash::digest(&key_a));
        if key_a == key_b {
            prop_assert_eq!(comm_a, comm_b);
        }
        prop_assert_eq!(references_rotation(&after, &target), after.contains(&target));
    }
}

#[test]
fn issuer_rotation_and_setup_constants_match_contract() {
    assert_eq!(GENESIS_RECORD_EXTENSION, "genesis");
    assert_eq!(ISSUER_ROTATION_KIND, "issuer.rotation");
    assert!(!SUCCESSOR_PROOF_DOMAIN.is_empty());
    assert!(is_rotation_kind(ISSUER_ROTATION_KIND));
    assert!(!is_rotation_kind("issuer.other"));
}
