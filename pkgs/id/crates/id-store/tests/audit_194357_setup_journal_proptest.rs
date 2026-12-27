//! Property-based tests for `id_store::setup_journal` (audit batch 194357).
//!
//! Covers `DirGenesisPublisher` path formatting, publish/read-back durability,
//! idempotent re-publication, conflict refusal for distinct geneses of the same
//! identity, damaged-file error reporting (never silent `None`), and
//! cross-identity mismatch rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;
use tempfile::tempdir;

const BASE_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn make_genesis(key_bytes: [u8; 32], entropy_xor: u8, day_offset: u64) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&key_bytes);
    let identity = key.verifying_key().to_bytes();
    let codes = GeneratedRecoveryCodes::from_entropy(&identity, |slot| {
        [entropy_xor ^ slot.index(); 13]
    });
    let day = AdvisoryDay::containing(BASE_DAY.saturating_add(day_offset.saturating_mul(86_400)));
    GenesisArtefacts::sign(&key, CustodyVariant::B, &codes, day).expect("sign genesis")
}

proptest! {
    #[test]
    fn record_path_uses_hex_identity_and_extension(identity in prop::array::uniform32(any::<u8>())) {
        let dir = tempdir().expect("tempdir");
        let publisher = DirGenesisPublisher::new(dir.path());
        prop_assert_eq!(publisher.dir(), dir.path());

        let path = publisher.record_path(&identity);
        let expected_name = format!("{}.{GENESIS_RECORD_EXTENSION}", hex::encode(identity));
        prop_assert_eq!(path.file_name().and_then(|s| s.to_str()), Some(expected_name.as_str()));
        prop_assert_eq!(path.parent(), Some(dir.path()));
    }

    #[test]
    fn publish_roundtrip_idempotence_and_no_temp_leftovers(
        key_bytes in prop::array::uniform32(any::<u8>()),
        entropy_xor in any::<u8>(),
        day_offset in 0u64..30,
    ) {
        let dir = tempdir().expect("tempdir");
        let sub = dir.path().join("nested_genesis");
        let mut publisher = DirGenesisPublisher::new(&sub);
        let artefacts = make_genesis(key_bytes, entropy_xor, day_offset);
        let identity = artefacts.setup.statement.identity;

        prop_assert_eq!(publisher.published(&identity).expect("before publish"), None);

        publisher.publish(&artefacts).expect("first publish");
        prop_assert_eq!(
            publisher.published(&identity).expect("after publish"),
            Some(artefacts.clone())
        );

        // Re-publishing the exact same genesis must be idempotent.
        publisher.publish(&artefacts).expect("idempotent republish");
        prop_assert_eq!(
            publisher.published(&identity).expect("after republish"),
            Some(artefacts.clone())
        );

        // Only the single published genesis file remains (no leftover .tmp files).
        let entry_count = std::fs::read_dir(&sub).expect("read_dir").count();
        prop_assert_eq!(entry_count, 1);
    }

    #[test]
    fn conflicting_genesis_for_same_identity_is_refused(
        key_bytes in prop::array::uniform32(any::<u8>()),
        xor_a in any::<u8>(),
        xor_b in any::<u8>(),
    ) {
        prop_assume!(xor_a != xor_b);
        let dir = tempdir().expect("tempdir");
        let mut publisher = DirGenesisPublisher::new(dir.path());
        let first = make_genesis(key_bytes, xor_a, 0);
        let second = make_genesis(key_bytes, xor_b, 1);
        let identity = first.setup.statement.identity;

        publisher.publish(&first).expect("first publish");
        prop_assert!(publisher.publish(&second).is_err());
        // Original record remains intact.
        prop_assert_eq!(publisher.published(&identity).expect("read back"), Some(first));
    }

    #[test]
    fn damaged_or_foreign_record_returns_error_not_none(
        key_a in prop::array::uniform32(any::<u8>()),
        key_b in prop::array::uniform32(any::<u8>()),
        garbage in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(key_a != key_b);
        let dir = tempdir().expect("tempdir");
        let publisher = DirGenesisPublisher::new(dir.path());

        let art_a = make_genesis(key_a, 1, 0);
        let art_b = make_genesis(key_b, 2, 0);
        let id_a = art_a.setup.statement.identity;
        let id_b = art_b.setup.statement.identity;
        prop_assume!(id_a != id_b);

        // Corrupt bytes written at id_a's path must error, never return Ok(None).
        let path_a = publisher.record_path(&id_a);
        std::fs::write(&path_a, &garbage).expect("write garbage");
        prop_assert!(publisher.published(&id_a).is_err());

        // Valid genesis bytes for id_b placed at id_a's path must error as identity mismatch.
        let bytes_b = art_b.to_record_bytes().expect("encode b");
        std::fs::write(&path_a, &bytes_b).expect("write foreign genesis");
        prop_assert!(publisher.published(&id_a).is_err());
    }
}
