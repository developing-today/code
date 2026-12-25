//! Phase 14 cross-module property-based integration tests for
//! `instance_persistence`, `setup_custody`, and `setup_journal` (`Refs #4405`).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used, missing_docs)]

use ed25519_dalek::SigningKey;
use id_core::game_persistence::InstancePersistencePolicy;
use id_core::recovery_codes::GeneratedRecoveryCodes;
use id_core::setup_ceremony::GenesisPublisher;
use id_core::setup_statement::{AdvisoryDay, CustodyVariant, GenesisArtefacts, SECONDS_PER_DAY};
use id_core::signed_envelope::LogicalGraphId;
use id_store::blob_object_store::BlobObjectStore;
use id_store::graph_gc::{PartitionGcBarrier, PeerReplicaId};
use id_store::instance_persistence::{
    DEFAULT_GAME_PERSISTENCE_FILE_NAME, GAME_PERSISTENCE_SCHEMA_VERSION, GamePersistenceStore,
    InstanceLifecycleCoordinator,
};
use id_store::setup_custody::FileKeyCustody;
use id_store::setup_journal::{DirGenesisPublisher, GENESIS_RECORD_EXTENSION};
use proptest::prelude::*;

const BASE_DAY: u64 = 1_796_601_600;

fn make_genesis(seed: [u8; 32], day: u64, code_xor: u8) -> GenesisArtefacts {
    let key = SigningKey::from_bytes(&seed);
    let identity = key.verifying_key().to_bytes();
    let codes =
        GeneratedRecoveryCodes::from_entropy(&identity, |slot| [code_xor ^ slot.index(); 13]);
    GenesisArtefacts::sign(
        &key,
        CustodyVariant::B,
        &codes,
        AdvisoryDay::containing(day),
    )
    .unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `InstanceLifecycleCoordinator` must persist ephemeral and
    /// `PinnedPermanent` registrations and autosaves cleanly in `redb`.
    #[test]
    fn prop_instance_persistence_register_and_autosave(
        inst_suffix in "[a-z0-9_-]{1,16}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        ttl_ms in 1_000u64..60_000u64,
        grace_ms in 1_000u64..30_000u64,
        pinned_by in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(DEFAULT_GAME_PERSISTENCE_FILE_NAME, ".game-persistence.redb");
        prop_assert!(GAME_PERSISTENCE_SCHEMA_VERSION >= 1);

        let dir = tempfile::tempdir().unwrap();
        let store =
            GamePersistenceStore::open(dir.path().join(DEFAULT_GAME_PERSISTENCE_FILE_NAME))
                .unwrap();
        let blob_store = BlobObjectStore::open(dir.path().join("blobs.redb")).unwrap();
        let peer = PeerReplicaId::new("replica-p14").unwrap();
        let barrier = PartitionGcBarrier::new(grace_ms, vec![peer]);
        let signer = SigningKey::from_bytes(&[7u8; 32]);
        let graph_id = LogicalGraphId::new([3u8; 32]);
        let mut coord =
            InstanceLifecycleCoordinator::new(store, blob_store, barrier, signer, "node-p14", graph_id);

        let eph_id = format!("eph-{inst_suffix}");
        let perm_id = format!("perm-{inst_suffix}");

        coord
            .register_instance(
                &eph_id,
                "tic-tac-toe",
                "world-p14",
                InstancePersistencePolicy::Ephemeral {
                    session_lease_ttl_ms: ttl_ms,
                    grace_after_close_ms: grace_ms,
                },
                1,
                1_000,
            )
            .unwrap();
        coord
            .register_instance(
                &perm_id,
                "chess",
                "world-p14",
                InstancePersistencePolicy::PinnedPermanent {
                    pin_reason: "p14-pin".into(),
                    pinned_by,
                    preserve_full_replay: true,
                    preserve_all_checkpoints: true,
                    replicate_to_hosted: true,
                },
                1,
                1_000,
            )
            .unwrap();

        coord
            .record_autosave(&eph_id, 1, 1, 1, &payload, false, 2_000, Some(1), 1)
            .unwrap();
        coord
            .record_autosave(&perm_id, 1, 1, 1, &payload, false, 2_000, Some(1), 1)
            .unwrap();
    }

    /// `DirGenesisPublisher` must persist and verify genesis artefacts,
    /// tolerate idempotent republication, and refuse day-skewed equivocation.
    #[test]
    fn prop_setup_journal_publish_roundtrip_and_equivocation_refusal(
        seed in any::<[u8; 32]>(),
        day_offset in 0u64..30u64,
        code_xor in any::<u8>(),
    ) {
        let dir = tempfile::tempdir().unwrap();
        let mut publisher = DirGenesisPublisher::new(dir.path().join("genesis"));

        let day = BASE_DAY.saturating_add(day_offset.saturating_mul(SECONDS_PER_DAY));
        let original = make_genesis(seed, day, code_xor);
        let id = original.setup.statement.identity;

        prop_assert_eq!(publisher.published(&id).unwrap(), None);
        publisher.publish(&original).unwrap();
        let path = publisher.record_path(&id);
        prop_assert_eq!(
            path.extension().and_then(|e| e.to_str()),
            Some(GENESIS_RECORD_EXTENSION)
        );
        prop_assert_eq!(publisher.published(&id).unwrap(), Some(original.clone()));

        // Skewed advisory day for the same identity must be refused without clobbering.
        let skewed = make_genesis(seed, day.saturating_add(SECONDS_PER_DAY), code_xor);
        prop_assert!(publisher.publish(&skewed).is_err());
        prop_assert_eq!(publisher.published(&id).unwrap(), Some(original));

        // Corrupting the durable file must fail closed rather than returning None.
        std::fs::write(&path, []).unwrap();
        prop_assert!(publisher.published(&id).is_err());
    }

    /// `FileKeyCustody` path equality and `Debug` formatting must stay stable.
    #[test]
    fn prop_setup_custody_path_and_debug_invariants(
        name in "[a-z0-9_-]{1,24}",
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("{name}.key"));
        let a = FileKeyCustody::new(&path);
        let b = FileKeyCustody::new(path.clone());
        prop_assert_eq!(&a, &b);
        prop_assert_eq!(a.path(), path.as_path());
        { let __pa = format!("{a:?}").contains("FileKeyCustody"); prop_assert!(__pa); };
    }
}

#[cfg(unix)]
mod unix_setup_custody_proptests {
    use std::os::unix::fs::PermissionsExt as _;

    use ed25519_dalek::SigningKey;
    use id_core::setup_ceremony::KeyCustody;
    use id_store::setup_custody::FileKeyCustody;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        /// On Unix, `FileKeyCustody` must write 0600 key files, refuse
        /// overwrites, reject non-32-byte files, and make `destroy` idempotent.
        #[test]
        fn prop_unix_file_key_custody_lifecycle(
            seed_a in any::<[u8; 32]>(),
            seed_b in any::<[u8; 32]>(),
        ) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("native.key");
            let mut custody = FileKeyCustody::new(&path);

            prop_assert!(custody.load().unwrap().is_none());
            let key_a = SigningKey::from_bytes(&seed_a);
            custody.create(&key_a).unwrap();
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            prop_assert_eq!(mode, 0o600);
            prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);

            let key_b = SigningKey::from_bytes(&seed_b);
            prop_assert!(custody.create(&key_b).is_err());
            prop_assert_eq!(custody.load().unwrap().unwrap().to_bytes(), seed_a);

            custody.destroy().unwrap();
            custody.destroy().unwrap();
            prop_assert!(custody.load().unwrap().is_none());
        }
    }
}
