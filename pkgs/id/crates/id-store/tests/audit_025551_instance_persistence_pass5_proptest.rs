//! Pass-5 property-based audit tests for `id_store::instance_persistence` (Refs #18437).
//!
//! Validates:
//! - `GamePersistenceStore::in_memory()` instance creation, `put_autosave` monotonic
//!   payload persistence, stale-epoch write fencing, and BLAKE3-verified payload reads.
//! - Deterministic `export_snapshot` / `import_snapshot` round-trip into a fresh store.
//! - `transition_policy` promotion (`Ephemeral` -> `PinnedPermanent`), fail-closed
//!   demotion refusal when `allow_demotion = false`, and audited demotion when allowed.

use id_core::game_persistence::InstancePersistencePolicy;
use id_store::instance_persistence::{GamePersistenceStore, GamePersistenceStoreError};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    // Production identifiers must not be "." or contain ".."
    // (`validate_identifier` in id-core game_persistence); every other
    // string over this alphabet/length is valid, so filter exactly those.
    "[a-z0-9._-]{1,24}".prop_filter("valid identifier: not \".\" and no \"..\"", |id| {
        id != "." && !id.contains("..")
    })
}

fn arb_actor() -> impl Strategy<Value = [u8; 32]> {
    // Production requires a non-zero actor/pinned_by key.
    any::<[u8; 32]>().prop_filter("non-zero actor key", |actor| *actor != [0_u8; 32])
}

const fn ephemeral_policy() -> InstancePersistencePolicy {
    InstancePersistencePolicy::Ephemeral {
        session_lease_ttl_ms: 10_000,
        grace_after_close_ms: 5_000,
    }
}

const fn permanent_policy(reason: String, actor: [u8; 32]) -> InstancePersistencePolicy {
    InstancePersistencePolicy::PinnedPermanent {
        pin_reason: reason,
        pinned_by: actor,
        preserve_full_replay: true,
        preserve_all_checkpoints: true,
        replicate_to_hosted: true,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn autosave_persistence_epoch_fencing_and_verified_blob_reads(
        inst_id in arb_id(),
        app_id in arb_id(),
        world_id in arb_id(),
        epoch in 2_u64..1000,
        p1 in prop::collection::vec(any::<u8>(), 1..128),
        p2 in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        let store = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("in_memory failed: {err}")))?;

        let created = store
            .create_instance(&inst_id, &app_id, &world_id, ephemeral_policy(), epoch, 1_000)
            .map_err(|err| TestCaseError::fail(format!("create_instance failed: {err}")))?;
        prop_assert_eq!(&created.instance_id, &inst_id);

        // Stale write epoch (< current) must be rejected.
        let stale_res = store.put_autosave(&inst_id, 1, 1, epoch - 1, &p1, false, 1_500, None);
        prop_assert!(stale_res.is_err());

        // Valid write at current epoch persists payload and advances latest_autosave.
        store
            .put_autosave(&inst_id, 1, 1, epoch, &p1, false, 2_000, None)
            .map_err(|err| TestCaseError::fail(format!("put_autosave 1 failed: {err}")))?;
        store
            .put_autosave(&inst_id, 2, 1, epoch, &p2, true, 3_000, None)
            .map_err(|err| TestCaseError::fail(format!("put_autosave 2 failed: {err}")))?;

        let latest = store
            .latest_autosave(&inst_id)
            .map_err(|err| TestCaseError::fail(format!("latest_autosave failed: {err}")))?;
        let Some((ckpt, bytes)) = latest else {
            return Err(TestCaseError::fail("expected latest autosave"));
        };
        prop_assert_eq!(ckpt.tick, 2);
        prop_assert_eq!(&bytes, &p2);

        // Direct blob lookup verifies BLAKE3 digest matches payload.
        let expected_digest = *blake3::hash(&p2).as_bytes();
        prop_assert_eq!(
            store
                .get_blob_verified(&expected_digest)
                .map_err(|err| TestCaseError::fail(format!("get_blob_verified failed: {err}")))?,
            Some(p2)
        );
    }

    #[test]
    fn snapshot_export_import_roundtrips_instances_and_autosaves(
        inst_id in arb_id(),
        app_id in arb_id(),
        world_id in arb_id(),
        payload in prop::collection::vec(any::<u8>(), 1..128),
        actor in arb_actor(),
    ) {
        let src = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("src in_memory failed: {err}")))?;
        src.create_instance(&inst_id, &app_id, &world_id, ephemeral_policy(), 1, 1_000)
            .map_err(|err| TestCaseError::fail(format!("create_instance failed: {err}")))?;
        src.put_autosave(&inst_id, 10, 1, 1, &payload, true, 2_000, None)
            .map_err(|err| TestCaseError::fail(format!("put_autosave failed: {err}")))?;
        src.transition_policy(
            &inst_id,
            permanent_policy("archive".to_owned(), actor),
            "promote-for-snapshot",
            actor,
            false,
            3_000,
        )
        .map_err(|err| TestCaseError::fail(format!("transition_policy failed: {err}")))?;

        let snap = src
            .export_snapshot()
            .map_err(|err| TestCaseError::fail(format!("export_snapshot failed: {err}")))?;

        let dst = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("dst in_memory failed: {err}")))?;
        dst.import_snapshot(&snap)
            .map_err(|err| TestCaseError::fail(format!("import_snapshot failed: {err}")))?;

        let snap_roundtrip = dst
            .export_snapshot()
            .map_err(|err| TestCaseError::fail(format!("re-export failed: {err}")))?;
        prop_assert_eq!(snap_roundtrip, snap);

        let latest = dst
            .latest_autosave(&inst_id)
            .map_err(|err| TestCaseError::fail(format!("dst latest_autosave failed: {err}")))?;
        let Some((_, restored_bytes)) = latest else {
            return Err(TestCaseError::fail("expected restored autosave"));
        };
        prop_assert_eq!(restored_bytes, payload);
    }

    #[test]
    fn policy_transition_gates_demotion_and_records_history(
        inst_id in arb_id(),
        reason_pin in arb_id(),
        reason_demote in arb_id(),
        actor in arb_actor(),
    ) {
        let store = GamePersistenceStore::in_memory()
            .map_err(|err| TestCaseError::fail(format!("in_memory failed: {err}")))?;
        store
            .create_instance(&inst_id, "app", "world", ephemeral_policy(), 1, 1_000)
            .map_err(|err| TestCaseError::fail(format!("create_instance failed: {err}")))?;

        // Promotion Ephemeral -> PinnedPermanent succeeds even with allow_demotion = false.
        let (promoted, _) = store
            .transition_policy(
                &inst_id,
                permanent_policy(reason_pin, actor),
                "promote",
                actor,
                false,
                2_000,
            )
            .map_err(|err| TestCaseError::fail(format!("promote failed: {err}")))?;
        let promoted_pinned = matches!(
            promoted.policy,
            InstancePersistencePolicy::PinnedPermanent { .. }
        );
        prop_assert!(promoted_pinned);

        // Demotion PinnedPermanent -> Ephemeral fails when allow_demotion = false.
        let denied = store.transition_policy(
            &inst_id,
            ephemeral_policy(),
            &reason_demote,
            actor,
            false,
            3_000,
        );
        prop_assert!(matches!(denied, Err(GamePersistenceStoreError::Contract(_))));

        // Demotion succeeds when allow_demotion = true and appends to history.
        let (demoted, _) = store
            .transition_policy(
                &inst_id,
                ephemeral_policy(),
                &reason_demote,
                actor,
                true,
                4_000,
            )
            .map_err(|err| TestCaseError::fail(format!("demote failed: {err}")))?;
        let demoted_ephemeral = matches!(
            demoted.policy,
            InstancePersistencePolicy::Ephemeral { .. }
        );
        prop_assert!(demoted_ephemeral);

        let history = store
            .policy_history(&inst_id)
            .map_err(|err| TestCaseError::fail(format!("policy_history failed: {err}")))?;
        prop_assert_eq!(history.len(), 2);
    }
}
