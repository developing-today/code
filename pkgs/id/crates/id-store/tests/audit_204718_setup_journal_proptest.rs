//! Property-based tests for `id_store::setup_journal::DirGenesisPublisher`.
//!
//! Producer audit batch: 2026-12-25T20:47:18Z (Refs #4405, #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts};
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;
use tempfile::tempdir;

const BASE_DAY: u64 = 1_796_601_600; // 2026-12-07T00:00:00Z

fn make_artefacts(seed: [u8; 32], entropy_salt: u8, day_offset: u16) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&seed);
    let identity = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [entropy_salt ^ slot.index(); 13]);
    let day = BASE_DAY.saturating_add(u64::from(day_offset).saturating_mul(86_400));
    GenesisArtefacts::sign(
        &key,
        CustodyVariant::B,
        &codes,
        AdvisoryDay::containing(day),
    )
    .expect("valid genesis artefacts")
}

proptest! {
    #[test]
    fn record_path_uses_lowercase_hex_and_genesis_extension(identity in any::<[u8; 32]>()) {
        let dir = tempdir().unwrap();
        let publisher = DirGenesisPublisher::new(dir.path());
        prop_assert_eq!(publisher.dir(), dir.path());

        let path = publisher.record_path(&identity);
        let file_name = path.file_name().unwrap().to_string_lossy();
        let expected = format!("{}.{GENESIS_RECORD_EXTENSION}", hex::encode(identity));
        prop_assert_eq!(file_name.as_ref(), expected.as_str());
        prop_assert_eq!(path.parent().unwrap(), dir.path());
    }

    #[test]
    fn publish_roundtrip_and_idempotent_republish(
        seed in any::<[u8; 32]>(),
        salt in any::<u8>(),
        day_offset in 0u16..365u16,
    ) {
        let dir = tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("journal"));
        let artefacts = make_artefacts(seed, salt, day_offset);
        let identity = artefacts.setup.statement.identity;

        prop_assert!(publisher.published(&identity).unwrap().is_none());
        publisher.publish(&artefacts).unwrap();
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(artefacts.clone()));

        // Re-publishing the identical record is idempotent.
        publisher.publish(&artefacts).unwrap();
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(artefacts));
    }

    #[test]
    fn conflicting_genesis_for_same_identity_is_refused(
        seed in any::<[u8; 32]>(),
        salt_a in any::<u8>(),
        salt_b in any::<u8>(),
    ) {
        prop_assume!(salt_a != salt_b);
        let dir = tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("journal"));
        let first = make_artefacts(seed, salt_a, 0);
        let second = make_artefacts(seed, salt_b, 1);
        let identity = first.setup.statement.identity;

        publisher.publish(&first).unwrap();
        let err = publisher.publish(&second).unwrap_err();
        prop_assert!(!err.to_string().is_empty());
        prop_assert_eq!(publisher.published(&identity).unwrap(), Some(first));
    }

    #[test]
    fn damaged_on_disk_record_is_error_not_absence(
        seed in any::<[u8; 32]>(),
        garbage in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        let dir = tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("journal"));
        let artefacts = make_artefacts(seed, 7, 0);
        let identity = artefacts.setup.statement.identity;

        publisher.publish(&artefacts).unwrap();
        let path = publisher.record_path(&identity);
        std::fs::write(&path, &garbage).unwrap();
        prop_assert!(publisher.published(&identity).is_err());
    }
}
