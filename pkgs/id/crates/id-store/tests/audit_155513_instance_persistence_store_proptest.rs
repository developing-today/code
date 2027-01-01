//! Property-based audit suite for `id_store::instance_persistence::store`
//! (`pkgs/id/crates/id-store/src/instance_persistence/store.rs`).
//!
//! Refs #22035, #4405.
//! Telemetry: model=Gemini (generic runtime), UTC=2026-12-29T15:55:13Z,
//! local=2026-12-29T09:55:13-06:00.

use id_core::game_persistence::{GamePersistenceError, InstancePersistencePolicy};
use id_store::instance_persistence::{GamePersistenceStore, GamePersistenceStoreError};
use proptest::prelude::*;
use redb::{Database, TableDefinition};
use tempfile::tempdir;

const GP_BLOBS: TableDefinition<'static, &'static [u8], &'static [u8]> =
    TableDefinition::new("gp_blobs_v1");

fn pinned_policy(actor: [u8; 32]) -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: "audit-155513".to_owned(),
        pinned_by: actor,
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn prop_create_get_duplicate_and_reopen_roundtrip(
        inst in "inst-[a-z0-9]{2,12}",
        app in "app-[a-z0-9]{2,10}",
        world in "world-[a-z0-9]{2,10}",
        epoch in 1u64..1_000u64,
        t0 in 1u64..100_000u64,
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("inst.redb");
        let created = {
            let store = GamePersistenceStore::open(&path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let rec = store
                .create_instance(
                    inst.clone(),
                    app.clone(),
                    world.clone(),
                    InstancePersistencePolicy::default_autosaved(),
                    epoch,
                    t0,
                )
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let dup = store.create_instance(
                inst.clone(),
                app,
                world,
                InstancePersistencePolicy::default_autosaved(),
                epoch,
                t0 + 1,
            );
            prop_assert!(matches!(dup, Err(GamePersistenceStoreError::InstanceAlreadyExists(ref id)) if id == &inst), "expected InstanceAlreadyExists");
            rec
        };

        let reopened = GamePersistenceStore::open(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let fetched = reopened
            .get_instance(&inst)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(fetched, Some(created));
    }

    #[test]
    fn prop_write_lease_epoch_zero_and_stale_epoch_rejected(
        inst in "epoch-[a-z0-9]{2,10}",
        epoch in 2u64..1_000u64,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let store = GamePersistenceStore::in_memory()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let zero = store.create_instance(
            inst.clone(),
            "app-a",
            "world-a",
            InstancePersistencePolicy::default_autosaved(),
            0,
            10,
        );
        prop_assert!(matches!(
            zero,
            Err(GamePersistenceStoreError::Contract(GamePersistenceError::StaleWriteEpoch { .. }))
        ), "expected Contract");

        store
            .create_instance(
                inst.clone(),
                "app-a",
                "world-a",
                InstancePersistencePolicy::default_autosaved(),
                epoch,
                10,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let stale = store.put_autosave(&inst, 1, 1, epoch - 1, &payload, false, 20, None);
        prop_assert!(matches!(
            stale,
            Err(GamePersistenceStoreError::Contract(GamePersistenceError::StaleWriteEpoch { .. }))
        ), "expected Contract");

        let ok = store
            .put_autosave(&inst, 1, 1, epoch, &payload, false, 21, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(ok.checkpoint.seq, 1);
    }

    #[test]
    fn prop_autosave_payload_roundtrip_and_corrupt_blob_detection(
        inst in "blob-[a-z0-9]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 1..=128),
    ) {
        let dir = tempdir().map_err(|e| TestCaseError::fail(e.to_string()))?;
        let path = dir.path().join("blobs.redb");
        let digest = {
            let store = GamePersistenceStore::open(&path)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            store
                .create_instance(
                    inst.clone(),
                    "app-b",
                    "world-b",
                    InstancePersistencePolicy::default_autosaved(),
                    1,
                    100,
                )
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let out = store
                .put_autosave(&inst, 10, 1, 1, &payload, true, 101, None)
                .map_err(|e| TestCaseError::fail(e.to_string()))?;
            let (cp, bytes) = store
                .latest_autosave(&inst)
                .map_err(|e| TestCaseError::fail(e.to_string()))?
                .ok_or_else(|| TestCaseError::fail("missing autosave"))?;
            prop_assert_eq!(cp, out.checkpoint.clone());
            prop_assert_eq!(bytes, payload.clone());
            out.checkpoint.state_blake3
        };

        // Tamper with stored blob bytes in gp_blobs_v1.
        {
            let db = Database::open(&path).map_err(|e| TestCaseError::fail(e.to_string()))?;
            let tx = db.begin_write().map_err(|e| TestCaseError::fail(e.to_string()))?;
            {
                let mut blobs = tx
                    .open_table(GP_BLOBS)
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
                let mut bad = payload;
                if let Some(first) = bad.first_mut() {
                    *first ^= 0xFF;
                }
                blobs
                    .insert(digest.as_slice(), bad.as_slice())
                    .map_err(|e| TestCaseError::fail(e.to_string()))?;
            }
            tx.commit().map_err(|e| TestCaseError::fail(e.to_string()))?;
        }

        let reopened = GamePersistenceStore::open(&path)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let res = reopened.get_blob_verified(&digest);
        prop_assert!(matches!(res, Err(GamePersistenceStoreError::CorruptBlob { .. })), "expected CorruptBlob");
    }

    #[test]
    fn prop_policy_transition_audited_and_demotion_gated(
        inst in "pol-[a-z0-9]{2,10}",
        actor in prop::array::uniform32(any::<u8>()),
        t0 in 1u64..10_000u64,
    ) {
        let store = GamePersistenceStore::in_memory()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        store
            .create_instance(inst.clone(), "app-p", "world-p", pinned_policy(actor), 1, t0)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let blocked = store.transition_policy(
            &inst,
            InstancePersistencePolicy::default_autosaved(),
            "blocked demotion",
            actor,
            false,
            t0 + 1,
        );
        prop_assert!(blocked.is_err());

        let (updated, tr) = store
            .transition_policy(
                &inst,
                InstancePersistencePolicy::default_autosaved(),
                "explicit demotion",
                actor,
                true,
                t0 + 2,
            )
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(updated.policy, InstancePersistencePolicy::default_autosaved());
        prop_assert_eq!(tr.seq, 1);

        let history = store
            .policy_history(&inst)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(history.len(), 1);
        prop_assert_eq!(history.first(), Some(&tr));
    }

    #[test]
    fn prop_export_and_import_snapshot_roundtrips_identical_state(
        inst in "snap-[a-z0-9]{2,10}",
        payload in prop::collection::vec(any::<u8>(), 1..=64),
    ) {
        let src = GamePersistenceStore::in_memory()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        src.create_instance(
            inst.clone(),
            "app-s",
            "world-s",
            InstancePersistencePolicy::default_autosaved(),
            1,
            50,
        )
        .map_err(|e| TestCaseError::fail(e.to_string()))?;
        src.put_autosave(&inst, 5, 1, 1, &payload, false, 51, None)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;

        let snap = src
            .export_snapshot()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let dst = GamePersistenceStore::in_memory()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        dst.import_snapshot(&snap)
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        let snap2 = dst
            .export_snapshot()
            .map_err(|e| TestCaseError::fail(e.to_string()))?;
        prop_assert_eq!(snap2, snap);
    }
}
