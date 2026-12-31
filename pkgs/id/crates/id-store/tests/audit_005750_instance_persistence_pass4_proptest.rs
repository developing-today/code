//! Pass-4 property-based tests for `instance_persistence` ACID `redb` store
//! creation, lease-epoch fencing, fresh-delete guards, BLAKE3 content
//! addressing, and verified snapshot export/import round-trips
//! (Refs #18437, #22304).

#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{GamePersistenceStore, GamePersistenceStoreError};
use proptest::prelude::*;

fn id_strategy() -> BoxedStrategy<String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,14}")
        .map(Strategy::boxed)
        .unwrap_or_else(|_| Just("inst-1".to_owned()).boxed())
}

fn ephemeral_policy(ttl_ms: u64, grace_ms: u64) -> InstancePersistencePolicy {
    InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: ttl_ms,
        grace_after_close_ms: grace_ms,
    }
}

fn permanent_policy(reason: String, actor: [u8; 32]) -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: reason,
        pinned_by: actor,
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// `GamePersistenceStore` must reject epoch `0` and duplicate instance IDs,
    /// allow `delete_fresh_instance` strictly before any modification, enforce
    /// monotonic `write_lease_epoch` on `put_autosave`, and store verified
    /// BLAKE3 blobs retrievable via `get_blob_verified`.
    #[test]
    fn prop_store_create_autosave_fencing_and_delete_fresh(
        inst_a in id_strategy(),
        inst_b in id_strategy(),
        app_id in id_strategy(),
        world_id in id_strategy(),
        epoch_start in 2u64..=20u64,
        base_ms in 1_000u64..=50_000u64,
        payload_1 in proptest::collection::vec(any::<u8>(), 1..=64),
        payload_2 in proptest::collection::vec(any::<u8>(), 1..=64),
    ) {
        prop_assume!(inst_a != inst_b);
        let store = GamePersistenceStore::in_memory().expect("in-memory store");
        let policy = ephemeral_policy(10_000, 5_000);

        // Epoch 0 must fail closed.
        prop_assert!(
            store
                .create_instance(&inst_a, &app_id, &world_id, policy.clone(), 0, base_ms)
                .is_err()
        );

        // Fresh create -> delete_fresh_instance removes it cleanly.
        store
            .create_instance(&inst_b, &app_id, &world_id, policy.clone(), epoch_start, base_ms)
            .expect("create inst_b");
        prop_assert!(store.delete_fresh_instance(&inst_b).expect("delete fresh b"));
        prop_assert!(!store.delete_fresh_instance(&inst_b).expect("delete missing b"));
        prop_assert!(store.get_instance(&inst_b).expect("get b").is_none());

        // Create inst_a and reject duplicate creation.
        let rec_a = store
            .create_instance(&inst_a, &app_id, &world_id, policy.clone(), epoch_start, base_ms)
            .expect("create inst_a");
        prop_assert_eq!(rec_a.write_lease_epoch, epoch_start);
        prop_assert!(matches!(
            store.create_instance(&inst_a, &app_id, &world_id, policy, epoch_start, base_ms),
            Err(GamePersistenceStoreError::InstanceAlreadyExists(_))
        ));

        // Stale write epoch (< active) must be rejected without mutating state.
        prop_assert!(
            store
                .put_autosave(
                    &inst_a,
                    1,
                    1,
                    epoch_start - 1,
                    &payload_1,
                    false,
                    base_ms + 100,
                    Some(1),
                )
                .is_err()
        );
        prop_assert!(store.latest_autosave(&inst_a).expect("latest none").is_none());

        // Valid autosave advances sequence and stores verified blob.
        let out1 = store
            .put_autosave(
                &inst_a,
                1,
                1,
                epoch_start,
                &payload_1,
                false,
                base_ms + 100,
                Some(1),
            )
            .expect("autosave 1");
        let digest1 = out1.checkpoint.state_blake3;
        prop_assert_eq!(
            store.get_blob_verified(&digest1).expect("get blob 1"),
            Some(payload_1)
        );

        // Modified instance must NOT be deleted by `delete_fresh_instance`.
        prop_assert!(!store.delete_fresh_instance(&inst_a).expect("delete modified a"));
        prop_assert!(store.get_instance(&inst_a).expect("get a").is_some());

        // Second autosave at higher epoch updates latest_autosave.
        let out2 = store
            .put_autosave(
                &inst_a,
                2,
                1,
                epoch_start + 1,
                &payload_2,
                true,
                base_ms + 200,
                Some(2),
            )
            .expect("autosave 2");
        let latest = store
            .latest_autosave(&inst_a)
            .expect("latest 2")
            .expect("latest present");
        // Production: latest_autosave returns (checkpoint, payload bytes)
        // (instance_persistence/store.rs latest_autosave).
        prop_assert_eq!(latest.0, out2.checkpoint);
        prop_assert_eq!(latest.1, payload_2);
    }

    /// `export_snapshot` -> `import_snapshot` must round-trip instances,
    /// policy history, autosaves, and blobs identically, and fail closed with
    /// `CorruptBlob` on any tampered blob entry without mutating the target.
    #[test]
    fn prop_store_snapshot_export_import_roundtrip_and_corrupt_blob_guard(
        inst_id in id_strategy(),
        app_id in id_strategy(),
        world_id in id_strategy(),
        actor in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
    ) {
        let src = GamePersistenceStore::in_memory().expect("src store");
        src.create_instance(&inst_id, &app_id, &world_id, ephemeral_policy(10_000, 5_000), 1, 1_000)
            .expect("create");
        src.transition_policy(
            &inst_id,
            permanent_policy("keep-for-audit".to_owned(), actor),
            "promote-pass4",
            actor,
            false,
            2_000,
        )
        .expect("promote");
        src.put_autosave(&inst_id, 1, 1, 1, &payload, true, 3_000, Some(1))
            .expect("autosave");

        let snap = src.export_snapshot().expect("export src");
        let dst = GamePersistenceStore::in_memory().expect("dst store");
        dst.import_snapshot(&snap).expect("import valid snapshot");
        let roundtripped = dst.export_snapshot().expect("export dst");
        prop_assert_eq!(&roundtripped, &snap);

        // Tamper with one blob in the snapshot -> import must fail closed with CorruptBlob.
        let mut corrupt = snap.clone();
        if let Some((_, blob_bytes)) = corrupt.blobs_hex.iter_mut().next() {
            if let Some(first) = blob_bytes.first_mut() {
                *first ^= 0xFF;
            }
            let fresh_dst = GamePersistenceStore::in_memory().expect("fresh dst");
            let corrupt_import = fresh_dst.import_snapshot(&corrupt);
            let is_corrupt_blob = matches!(
                corrupt_import,
                Err(GamePersistenceStoreError::CorruptBlob { .. })
            );
            prop_assert!(is_corrupt_blob);
            prop_assert!(fresh_dst.list_instances().expect("empty dst").is_empty());
        }
    }

    /// `put_blob` must be content-addressed by BLAKE3-256, idempotent across
    /// duplicate writes, and lossless through `get_blob_verified`.
    #[test]
    fn prop_blob_content_addressing_idempotence(
        bytes in proptest::collection::vec(any::<u8>(), 0..=128),
    ) {
        let store = GamePersistenceStore::in_memory().expect("store");
        let expected_digest = *blake3::hash(&bytes).as_bytes();
        let d1 = store.put_blob(&bytes).expect("put 1");
        let d2 = store.put_blob(&bytes).expect("put 2");
        prop_assert_eq!(d1, expected_digest);
        prop_assert_eq!(d2, expected_digest);
        prop_assert_eq!(
            store.get_blob_verified(&d1).expect("get verified"),
            Some(bytes)
        );
    }
}
