//! Property-based tests for `id_worlds::world::coordinator` (`#20785`).
//!
//! Verifies the region-seam handoff state machine invariants: monotonic epoch
//! and region-map transitions, idempotent receipt observation, payload digest
//! conflict rejection, cancellation fencing after export dispatch/observation,
//! journal recovery equivalence, and jurisdiction partition enforcement.

use std::path::Path;

use id_worlds::host::{HostFile, WorldRecord};
use id_worlds::world::{
    Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffStage, ImportReceipt,
    ObserveOutcome, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

/// Build a `WorldRecord` carrying `jurisdiction` through the public
/// catalog seam (`HostFile::bind_jurisdiction`), as current production
/// requires for `Coordinator::new_for_world`.
fn world_with_jurisdiction(jurisdiction: &str) -> Result<WorldRecord, TestCaseError> {
    let mut host = HostFile::empty(Path::new("/srv/id-worlds"));
    host.worlds
        .insert("arena".to_owned(), WorldRecord::default());
    host.bind_jurisdiction("arena", jurisdiction)
        .map_err(|err| {
            TestCaseError::fail(format!(
                "bind_jurisdiction failed for {jurisdiction}: {err}"
            ))
        })?;
    host.worlds
        .remove("arena")
        .ok_or_else(|| TestCaseError::fail("arena world missing after bind_jurisdiction"))
}

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

/// Jurisdiction labels are restricted by production validation to
/// lowercase ASCII letters, digits and `-` (no `_`).
fn arb_jurisdiction() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,15}"
}

fn arb_hex_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}"
}

proptest! {
    /// Complete handoff lifecycle advances `owner_epoch` by +1, `region_map_epoch`
    /// by +1, transfers ownership to `target_region`, and replays identically
    /// through `Coordinator::recover`.
    #[test]
    fn full_handoff_lifecycle_advances_epochs_and_recovers_identically(
        init_map_epoch in 1_u64..10_000,
        init_owner_epoch in 1_u64..10_000,
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
        t_export_delta in 0_u64..30_000,
        t_import_delta in 0_u64..30_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(init_map_epoch);
        let Ok(()) = coord.register_owner(&entity, &source_region, init_owner_epoch) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let initial_owners = vec![(
            entity.clone(),
            EntityOwner {
                region: source_region.clone(),
                owner_epoch: init_owner_epoch,
            },
        )];

        // Same-region handoff must be refused.
        let same_err = coord.start_handoff(&handoff_id, &entity, &source_region, &module_hash, "v1", t0);
        prop_assert_eq!(same_err, Err(CoordinatorError::SameRegion));

        let Ok(()) = coord.start_handoff(&handoff_id, &entity, &target_region, &module_hash, "v1", t0) else {
            return Err(TestCaseError::fail("start_handoff failed"));
        };

        // Second concurrent handoff on same entity must be refused.
        let dup_err = coord.start_handoff("other-handoff", &entity, &target_region, &module_hash, "v1", t0);
        prop_assert_eq!(dup_err, Err(CoordinatorError::HandoffAlreadyActive(entity.clone())));

        // Dispatch permit is idempotent before export observation.
        let Ok(p1) = coord.mark_export_dispatched(&handoff_id) else {
            return Err(TestCaseError::fail("first mark_export_dispatched failed"));
        };
        let Ok(p2) = coord.mark_export_dispatched(&handoff_id) else {
            return Err(TestCaseError::fail("second mark_export_dispatched failed"));
        };
        prop_assert_eq!(p1, p2);

        // Once export is dispatched, cancellation is fenced.
        let cancel_after_dispatch = coord.cancel(&handoff_id, "too-late", false);
        prop_assert_eq!(cancel_after_dispatch, Err(CoordinatorError::ExportAlreadyCommitted));

        let export_at = t0.saturating_add(t_export_delta);
        let export_receipt = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: init_owner_epoch,
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest.clone(),
        };
        let Ok(exp1) = coord.observe_export(&export_receipt, export_at) else {
            return Err(TestCaseError::fail("observe_export failed"));
        };
        prop_assert_eq!(exp1, ObserveOutcome::Appended);
        let Ok(exp2) = coord.observe_export(&export_receipt, export_at.saturating_add(1)) else {
            return Err(TestCaseError::fail("duplicate observe_export failed"));
        };
        prop_assert_eq!(exp2, ObserveOutcome::AlreadyRecorded);

        let import_at = export_at.saturating_add(t_import_delta);
        let import_receipt = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: init_owner_epoch,
            new_owner_epoch: init_owner_epoch.saturating_add(1),
            program_module_hash: module_hash,
            payload_schema: "v1".to_owned(),
            payload_digest: digest.clone(),
        };
        let Ok(imp1) = coord.observe_import(&import_receipt, import_at) else {
            return Err(TestCaseError::fail("observe_import failed"));
        };
        prop_assert_eq!(imp1, ObserveOutcome::Appended);
        let Ok(imp2) = coord.observe_import(&import_receipt, import_at.saturating_add(1)) else {
            return Err(TestCaseError::fail("duplicate observe_import failed"));
        };
        prop_assert_eq!(imp2, ObserveOutcome::AlreadyRecorded);

        let Ok(completion) = coord.complete(&handoff_id) else {
            return Err(TestCaseError::fail("complete failed"));
        };
        prop_assert_eq!(completion.entity_ref, entity.clone());
        prop_assert_eq!(completion.source_region, source_region);
        prop_assert_eq!(completion.target_region, target_region);
        prop_assert_eq!(completion.new_owner_epoch, init_owner_epoch.saturating_add(1));
        prop_assert_eq!(completion.new_region_map_epoch, init_map_epoch.saturating_add(1));
        prop_assert_eq!(completion.payload_digest, digest);

        // Recovery from journal reproduces identical owner, epoch, and active state.
        let Ok(recovered) = Coordinator::recover(
            coord.journal().to_vec(),
            init_map_epoch,
            initial_owners,
        ) else {
            return Err(TestCaseError::fail("Coordinator::recover failed"));
        };
        prop_assert_eq!(recovered.region_map_epoch(), coord.region_map_epoch());
        prop_assert_eq!(recovered.owner_of(&entity), coord.owner_of(&entity));
        prop_assert!(recovered.active_handoff(&entity).is_none());
    }

    /// Conflicting payload digests on a duplicate export or import receipt are
    /// always rejected with `CoordinatorError::DigestConflict` without mutating
    /// the journal or active handoff stage.
    #[test]
    fn digest_conflict_is_rejected_without_mutation(
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest_a in arb_hex_digest(),
        digest_b in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
    ) {
        prop_assume!(source_region != target_region);
        prop_assume!(digest_a != digest_b);

        let mut coord = Coordinator::new(1);
        let Ok(()) = coord.register_owner(&entity, &source_region, 1) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let Ok(()) = coord.start_handoff(&handoff_id, &entity, &target_region, &module_hash, "v1", t0) else {
            return Err(TestCaseError::fail("start_handoff failed"));
        };

        let export_a = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: 1,
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest_a,
        };
        let Ok(ObserveOutcome::Appended) = coord.observe_export(&export_a, t0) else {
            return Err(TestCaseError::fail("observe_export A failed"));
        };
        let journal_len = coord.journal().len();

        let export_b = ExportReceipt {
            payload_digest: digest_b.clone(),
            ..export_a
        };
        let conflict_exp = coord.observe_export(&export_b, t0.saturating_add(1));
        prop_assert_eq!(
            conflict_exp,
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );
        prop_assert_eq!(coord.journal().len(), journal_len);

        let bad_import = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region,
            target_region,
            destination_jurisdiction: None,
            prior_owner_epoch: 1,
            new_owner_epoch: 2,
            program_module_hash: module_hash,
            payload_schema: "v1".to_owned(),
            payload_digest: digest_b,
        };
        let conflict_imp = coord.observe_import(&bad_import, t0.saturating_add(2));
        prop_assert_eq!(
            conflict_imp,
            Err(CoordinatorError::DigestConflict {
                handoff_id,
            })
        );
        prop_assert_eq!(coord.journal().len(), journal_len);
        if let Some(active) = coord.active_handoff(&entity) {
            prop_assert_eq!(active.stage, HandoffStage::ExportObserved);
        } else {
            return Err(TestCaseError::fail("expected active handoff to remain"));
        }
    }

    /// Pre-dispatch cancellation succeeds only when `source_export_exists == false`,
    /// restores clean ownership with no active handoff, and `reconcile` never
    /// infers completion from a destination import receipt alone.
    #[test]
    fn cancellation_and_reconcile_safety_invariants(
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(5);
        let Ok(()) = coord.register_owner(&entity, &source_region, 3) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let Ok(()) = coord.start_handoff(&handoff_id, &entity, &target_region, &module_hash, "v1", t0) else {
            return Err(TestCaseError::fail("start_handoff failed"));
        };

        // Reconcile with only destination receipt refuses to infer completion.
        let import_only = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: 3,
            new_owner_epoch: 4,
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest,
        };
        let rec = coord.reconcile(&handoff_id, None, Some(&import_only), t0.saturating_add(1));
        prop_assert_eq!(rec, Ok(ReconcileOutcome::AwaitingSourceReceipt));

        // Cancel fails if source_export_exists is true.
        prop_assert_eq!(
            coord.cancel(&handoff_id, "probe-found-export", true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
        // Cancel succeeds when source export is proven absent and not dispatched.
        let Ok(()) = coord.cancel(&handoff_id, "clean-abort", false) else {
            return Err(TestCaseError::fail("clean cancel failed"));
        };
        prop_assert!(coord.active_handoff(&entity).is_none());
        prop_assert_eq!(
            coord.owner_of(&entity),
            Some(EntityOwner {
                region: source_region,
                owner_epoch: 3,
            })
        );
    }

    /// Jurisdiction-bound coordinators enforce exact partition equality on both
    /// owner registration and handoff start, and `in_transit_status` transitions
    /// to `TransitStage::Stuck` at `STUCK_THRESHOLD_MS`.
    #[test]
    fn jurisdiction_enforcement_and_stuck_transit_stage(
        world_jurisdiction in arb_jurisdiction(),
        other_jurisdiction in arb_jurisdiction(),
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
    ) {
        prop_assume!(world_jurisdiction != other_jurisdiction);
        prop_assume!(source_region != target_region);

        let world = world_with_jurisdiction(&world_jurisdiction)?;
        let Ok(mut coord) = Coordinator::new_for_world(&world, &world_jurisdiction, 1) else {
            return Err(TestCaseError::fail("new_for_world failed"));
        };
        prop_assert_eq!(coord.world_jurisdiction(), Some(world_jurisdiction.as_str()));

        // Mismatched or missing jurisdiction must be rejected.
        prop_assert_eq!(
            coord.register_owner_in_jurisdiction(&entity, &source_region, 1, None),
            Err(CoordinatorError::WorldJurisdictionUnassigned)
        );
        prop_assert_eq!(
            coord.register_owner_in_jurisdiction(
                &entity,
                &source_region,
                1,
                Some(&other_jurisdiction),
            ),
            Err(CoordinatorError::PartitionMismatch)
        );

        let Ok(()) = coord.register_owner_in_jurisdiction(
            &entity,
            &source_region,
            1,
            Some(&world_jurisdiction),
        ) else {
            return Err(TestCaseError::fail("matching register_owner_in_jurisdiction failed"));
        };

        prop_assert_eq!(
            coord.start_handoff_in_jurisdiction(
                &handoff_id,
                &entity,
                &target_region,
                Some(&other_jurisdiction),
                &module_hash,
                "v1",
                t0,
            ),
            Err(CoordinatorError::PartitionMismatch)
        );

        let Ok(()) = coord.start_handoff_in_jurisdiction(
            &handoff_id,
            &entity,
            &target_region,
            Some(&world_jurisdiction),
            &module_hash,
            "v1",
            t0,
        ) else {
            return Err(TestCaseError::fail("matching start_handoff_in_jurisdiction failed"));
        };

        let export_receipt = ExportReceipt {
            handoff_id,
            entity_ref: entity.clone(),
            source_region,
            target_region,
            destination_jurisdiction: Some(world_jurisdiction),
            prior_owner_epoch: 1,
            program_module_hash: module_hash,
            payload_schema: "v1".to_owned(),
            payload_digest: digest,
        };
        let Ok(ObserveOutcome::Appended) = coord.observe_export(&export_receipt, t0) else {
            return Err(TestCaseError::fail("observe_export failed"));
        };

        let before_stuck = coord.in_transit_status(&entity, t0.saturating_add(STUCK_THRESHOLD_MS - 1));
        prop_assert_eq!(before_stuck.map(|s| s.stage), Some(TransitStage::Exported));

        // Production `is_stuck` is strict: idle must EXCEED the threshold
        // (world/coordinator.rs `idle_ms(now_ms) > STUCK_THRESHOLD_MS`; its
        // inline tests pin not-stuck at exactly +THRESHOLD, stuck at +1).
        let at_threshold = coord.in_transit_status(&entity, t0.saturating_add(STUCK_THRESHOLD_MS));
        prop_assert_eq!(at_threshold.map(|s| s.stage), Some(TransitStage::Exported));

        let at_stuck = coord.in_transit_status(&entity, t0.saturating_add(STUCK_THRESHOLD_MS + 1));
        prop_assert_eq!(at_stuck.map(|s| s.stage), Some(TransitStage::Stuck));
    }
}
