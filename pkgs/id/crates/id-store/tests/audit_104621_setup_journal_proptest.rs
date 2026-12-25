//! Property-based audit tests for `id_store::setup_journal` (slice 104621).
//!
//! Validates durable publish/read-back fidelity, zero leftover temporary files,
//! idempotent re-publication, conflicting-genesis refusal per identity, and
//! fail-closed error reporting on corrupted or swapped on-disk records.
//!
//! Refs #5884, #20411, #4405, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;
use tempfile::tempdir;

fn build_genesis(key_seed: [u8; 32], code_salt: u8, day_secs: u64) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&key_seed);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        [code_salt ^ slot.index(); 13]
    });
    GenesisArtefacts::sign(
        &key,
        CustodyVariant::B,
        &codes,
        AdvisoryDay::containing(day_secs),
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn publish_roundtrip_idempotence_and_conflict_refusal(
        seed_a in prop::array::uniform32(any::<u8>()),
        salt_a in any::<u8>(),
        day_offset in 0u64..=365u64,
    ) {
        let dir = tempdir().unwrap();
        let genesis_dir = dir.path().join("genesis");
        let mut publisher = DirGenesisPublisher::new(&genesis_dir);
        let day_secs = 1_796_601_600u64.saturating_add(day_offset.saturating_mul(86_400));

        let artefacts = build_genesis(seed_a, salt_a, day_secs);
        let identity = artefacts.setup.statement.identity;

        // Absent before publish.
        prop_assert_eq!(publisher.published(&identity).unwrap(), None);

        // Publish persists canonical bytes and leaves no temporary files behind.
        publisher.publish(&artefacts).unwrap();
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(artefacts.clone()));
        let record_path = publisher.record_path(&identity);
        prop_assert_eq!(
            record_path.extension().and_then(|e| e.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        prop_assert_eq!(
            std::fs::read(&record_path).unwrap(),
            artefacts.to_record_bytes().unwrap()
        );
        prop_assert_eq!(std::fs::read_dir(publisher.dir()).unwrap().count(), 1);

        // Republishing identical artefacts is idempotent.
        publisher.publish(&artefacts).unwrap();
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(artefacts.clone()));

        // Publishing a distinct valid genesis for the same identity must fail
        // without overwriting the persisted record.
        let conflicting = build_genesis(seed_a, salt_a.wrapping_add(1), day_secs);
        prop_assert_ne!(
            conflicting.to_record_bytes().unwrap(),
            artefacts.to_record_bytes().unwrap()
        );
        prop_assert!(publisher.publish(&conflicting).is_err());
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(artefacts));
    }

    #[test]
    fn damaged_or_identity_swapped_records_fail_closed(
        seed_a in prop::array::uniform32(any::<u8>()),
        seed_b in prop::array::uniform32(any::<u8>()),
        flip_pos in any::<usize>(),
    ) {
        prop_assume!(seed_a != seed_b);
        let dir = tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("records"));
        let day_secs = 1_796_601_600u64;

        let art_a = build_genesis(seed_a, 1, day_secs);
        let art_b = build_genesis(seed_b, 2, day_secs);
        let id_a = art_a.setup.statement.identity;
        let id_b = art_b.setup.statement.identity;
        prop_assume!(id_a != id_b);

        publisher.publish(&art_a).unwrap();
        let path_a = publisher.record_path(&id_a);
        let orig_bytes = std::fs::read(&path_a).unwrap();

        // Single-byte corruption must return Err, never Ok(None).
        let mut damaged = orig_bytes.clone();
        let idx = flip_pos % damaged.len();
        damaged[idx] ^= 0xFF;
        std::fs::write(&path_a, &damaged).unwrap();
        prop_assert!(publisher.published(&id_a).is_err());

        // Swapping in another identity's valid genesis bytes must also fail closed.
        let bytes_b = art_b.to_record_bytes().unwrap();
        std::fs::write(&path_a, &bytes_b).unwrap();
        prop_assert!(publisher.published(&id_a).is_err());
    }
}
