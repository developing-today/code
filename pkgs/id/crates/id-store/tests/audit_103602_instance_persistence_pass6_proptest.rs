//! Pass 6 property-based tests for `id_store::instance_persistence`
//! (Refs #22304, Refs #18437, Refs #4405).
//!
//! Validates BLAKE3 content-addressed blob round-trips, instance creation epoch
//! fencing and fresh deletion, monotonic auto-save write fencing, and atomic
//! snapshot export/import integrity.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::game_persistence::{GamePersistenceError, InstancePersistencePolicy};
use id_store::instance_persistence::{GamePersistenceStore, GamePersistenceStoreError};
use proptest::prelude::*;

fn ephemeral_policy() -> InstancePersistencePolicy {
    InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: 10_000,
        grace_after_close_ms: 5_000,
    }
}

proptest! {
    #[test]
    fn blob_put_and_verified_roundtrip_is_content_addressed(
        payload in prop::collection::vec(any::<u8>(), 0..512),
        missing_digest in any::<[u8; 32]>(),
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();
        let digest_a = store.put_blob(&payload).unwrap();
        let digest_b = store.put_blob(&payload).unwrap();
        prop_assert_eq!(digest_a, digest_b);

        let loaded = store.get_blob_verified(&digest_a).unwrap();
        prop_assert_eq!(loaded.as_deref(), Some(payload.as_slice()));

        if missing_digest != digest_a {
            prop_assert_eq!(store.get_blob_verified(&missing_digest).unwrap(), None);
        }
    }

    #[test]
    fn instance_create_rejects_zero_epoch_and_fresh_delete_respects_state(
        suffix in "[a-z0-9]{1,12}",
        epoch in 1_u64..1_000,
        now_ms in 1_u64..100_000,
        payload in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();
        let inst_id = format!("inst-{suffix}");

        let zero_err = store.create_instance(
            &inst_id,
            "app-1",
            "world-1",
            ephemeral_policy(),
            0,
            now_ms,
        );
        let zero_stale = matches!(
            zero_err,
            Err(GamePersistenceStoreError::Contract(
                GamePersistenceError::StaleWriteEpoch { presented: 0, active: 1 }
            ))
        );
        prop_assert!(zero_stale);

        let created = store
            .create_instance(&inst_id, "app-1", "world-1", ephemeral_policy(), epoch, now_ms)
            .unwrap();
        prop_assert_eq!(created.write_lease_epoch, epoch);
        prop_assert_eq!(created.latest_autosave_seq, 0);

        // Fresh instance can be deleted once; second delete returns false.
        prop_assert!(store.delete_fresh_instance(&inst_id).unwrap());
        prop_assert!(!store.delete_fresh_instance(&inst_id).unwrap());
        prop_assert!(store.get_instance(&inst_id).unwrap().is_none());

        // Recreate and write an autosave; instance is no longer fresh.
        store
            .create_instance(&inst_id, "app-1", "world-1", ephemeral_policy(), epoch, now_ms)
            .unwrap();
        store
            .put_autosave(
                &inst_id,
                1,
                1,
                epoch,
                &payload,
                false,
                now_ms.saturating_add(10),
                Some(1),
            )
            .unwrap();
        prop_assert!(!store.delete_fresh_instance(&inst_id).unwrap());
    }

    #[test]
    fn autosave_fences_stale_epoch_and_snapshot_roundtrip_verifies_blobs(
        suffix in "[a-z0-9]{1,10}",
        base_epoch in 2_u64..500,
        payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..64), 1..5),
    ) {
        let store = GamePersistenceStore::in_memory().unwrap();
        let inst_id = format!("save-{suffix}");
        store
            .create_instance(&inst_id, "app-1", "world-1", ephemeral_policy(), base_epoch, 1_000)
            .unwrap();

        // Stale epoch strictly below base_epoch must be rejected.
        let stale = store.put_autosave(
            &inst_id,
            1,
            1,
            base_epoch - 1,
            &payloads[0],
            false,
            1_005,
            Some(1),
        );
        let stale_rejected = matches!(
            stale,
            Err(GamePersistenceStoreError::Contract(
                GamePersistenceError::StaleWriteEpoch { .. }
            ))
        );
        prop_assert!(stale_rejected);

        let mut last_seq = 0_u64;
        for (idx, body) in payloads.iter().enumerate() {
            let seq = u64::try_from(idx + 1).unwrap();
            let outcome = store
                .put_autosave(
                    &inst_id,
                    seq,
                    1,
                    base_epoch,
                    body,
                    idx == 0,
                    1_000_u64.saturating_add(seq * 10),
                    Some(seq),
                )
                .unwrap();
            prop_assert_eq!(outcome.checkpoint.seq, seq);
            let verified = store
                .get_blob_verified(&outcome.checkpoint.state_blake3)
                .unwrap();
            prop_assert_eq!(verified.as_deref(), Some(body.as_slice()));
            last_seq = seq;
        }

        let latest = store.latest_autosave(&inst_id).unwrap().unwrap();
        prop_assert_eq!(latest.0.seq, last_seq);

        // Snapshot export -> fresh store import preserves full state.
        let snapshot = store.export_snapshot().unwrap();
        let restored = GamePersistenceStore::in_memory().unwrap();
        restored.import_snapshot(&snapshot).unwrap();
        prop_assert_eq!(restored.list_instances().unwrap(), store.list_instances().unwrap());
        prop_assert_eq!(
            restored.list_autosaves(&inst_id).unwrap(),
            store.list_autosaves(&inst_id).unwrap()
        );

        // Tampering any blob payload in the snapshot must fail with CorruptBlob.
        let mut tampered = snapshot;
        if let Some((_, bytes)) = tampered.blobs_hex.iter_mut().next() {
            bytes.push(0xFF);
            let bad = restored.import_snapshot(&tampered);
            let corrupt = matches!(bad, Err(GamePersistenceStoreError::CorruptBlob { .. }));
            prop_assert!(corrupt);
        }
    }
}
