#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_store::instance_persistence::store`
//! (`pkgs/id/crates/id-store/src/instance_persistence/store.rs`).
//!
//! Validates BLAKE3-verified blob round-trips, monotonic sequence & epoch
//! fencing on `put_autosave`, rolling retention pruning with milestone
//! preservation, and lossless `export_snapshot`/`import_snapshot` migration.

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{
    DEFAULT_GAME_PERSISTENCE_FILE_NAME, GAME_PERSISTENCE_SCHEMA_VERSION, GamePersistenceStore,
};
use proptest::prelude::*;

#[test]
fn store_constants_match_contract() {
    assert_eq!(DEFAULT_GAME_PERSISTENCE_FILE_NAME, ".game-persistence.redb");
    assert_eq!(GAME_PERSISTENCE_SCHEMA_VERSION, 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn put_blob_and_get_blob_verified_round_trip_arbitrary_bytes(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        missing_digest in any::<[u8; 32]>(),
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();
        let digest = store.put_blob(&payload).unwrap();
        prop_assert_eq!(digest, *blake3::hash(&payload).as_bytes());
        prop_assert_eq!(store.get_blob_verified(&digest).unwrap(), Some(payload));

        if missing_digest != digest {
            prop_assert_eq!(store.get_blob_verified(&missing_digest).unwrap(), None);
        }
    }

    #[test]
    fn autosaves_and_snapshot_round_trip_preserve_latest_and_milestones(
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..96), 2..=6),
        keep_latest in 1_u32..=3,
        base_ms in 1_000_u64..50_000,
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();
        let policy = InstancePersistencePolicy::AutoSaved {
            autosave_every_ticks: 5,
            autosave_interval_ms: 1_000,
            keep_latest_checkpoints: keep_latest,
            keep_replay: true,
            backup_to_hosted: false,
            retention_grace_ms: 500,
        };
        store
            .create_instance("inst-1", "app-a", "world-a", policy, 1, base_ms)
            .unwrap();

        for (idx, payload) in payloads.iter().enumerate() {
            let seq = (idx as u64) + 1;
            let milestone = idx == 0;
            let outcome = store
                .put_autosave(
                    "inst-1",
                    seq * 10,
                    1,
                    1,
                    payload,
                    milestone,
                    base_ms + seq * 100,
                    Some(seq),
                )
                .unwrap();
            prop_assert_eq!(outcome.checkpoint.seq, seq);
        }

        let latest = store
            .latest_autosave("inst-1")
            .unwrap()
            .expect("latest autosave must exist");
        prop_assert_eq!(latest.0.seq, payloads.len() as u64);

        let retained = store.list_autosaves("inst-1").unwrap();
        prop_assert!(retained.iter().any(|c| c.seq == 1 && c.milestone));
        let non_milestones = retained.iter().filter(|c| !c.milestone).count();
        prop_assert!(non_milestones <= keep_latest as usize);

        let snapshot = store.export_snapshot().unwrap();
        let restored = GamePersistenceStore::in_memory().unwrap();
        restored.import_snapshot(&snapshot).unwrap();

        prop_assert_eq!(restored.list_instances().unwrap(), store.list_instances().unwrap());
        prop_assert_eq!(restored.list_autosaves("inst-1").unwrap(), retained);
        prop_assert_eq!(
            restored.get_blob_verified(&latest.0.payload_blob_id).unwrap(),
            Some(payloads.last().unwrap().clone())
        );
    }
}
