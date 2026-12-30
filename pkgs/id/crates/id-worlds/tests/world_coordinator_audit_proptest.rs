//! Property-based audit tests for `id_worlds::world::coordinator`.
//!
//! Verifies full handoff lifecycle (register -> start -> dispatch fence ->
//! observe_export -> observe_import -> complete), idempotent receipt delivery,
//! digest-conflict rejection, cancellation fencing, deterministic journal
//! replay (`Coordinator::recover`), reconciliation outcomes, and `in_transit_status`
//! / `STUCK_THRESHOLD_MS` boundaries.

use id_worlds::world::{
    Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffStage, ImportReceipt,
    ObserveOutcome, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,16}"
}

fn arb_hex_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}"
}

proptest! {
    #[test]
    fn full_handoff_lifecycle_idempotence_and_deterministic_recovery(
        initial_map_epoch in 0_u64..100_000,
        initial_owner_epoch in 0_u64..100_000,
        entity_ref in arb_id(),
        source_region in "[a-m][a-z0-9-]{1,10}",
        target_region in "[n-z][a-z0-9-]{1,10}",
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        schema in arb_id(),
        digest in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
        dt1 in 1_u64..10_000,
        dt2 in 1_u64..10_000,
    ) {
        let mut coord = Coordinator::new(initial_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, &source_region, initial_owner_epoch).is_ok());

        // Same-region handoff refused
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity_ref, &source_region, &module_hash, &schema, t0),
            Err(CoordinatorError::SameRegion)
        );

        // Start handoff
        prop_assert!(
            coord
                .start_handoff(&handoff_id, &entity_ref, &target_region, &module_hash, &schema, t0)
                .is_ok()
        );
        prop_assert!(coord.in_transit_status(&entity_ref, t0).is_none());

        // Serialized per entity and cannot re-register while active
        prop_assert_eq!(
            coord.start_handoff("other-id", &entity_ref, &target_region, &module_hash, &schema, t0),
            Err(CoordinatorError::HandoffAlreadyActive(entity_ref.clone()))
        );
        prop_assert!(matches!(
            coord.register_owner(&entity_ref, &target_region, initial_owner_epoch),
            Err(CoordinatorError::InvalidTransition(_))
        ));

        // Dispatch fence is idempotent and blocks cancellation
        let Ok(permit1) = coord.mark_export_dispatched(&handoff_id) else {
            return Err(TestCaseError::fail("mark_export_dispatched failed"));
        };
        let Ok(permit2) = coord.mark_export_dispatched(&handoff_id) else {
            return Err(TestCaseError::fail("second mark_export_dispatched failed"));
        };
        prop_assert_eq!(permit1, permit2);
        prop_assert_eq!(
            coord.cancel(&handoff_id, "late cancel", false),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );

        let export_receipt = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: initial_owner_epoch,
            program_module_hash: module_hash.clone(),
            payload_schema: schema.clone(),
            payload_digest: digest.clone(),
        };

        // Observe export + idempotent retry + digest conflict
        let t1 = t0.saturating_add(dt1);
        prop_assert_eq!(coord.observe_export(&export_receipt, t1), Ok(ObserveOutcome::Appended));
        prop_assert_eq!(
            coord.observe_export(&export_receipt, t1),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        let mut bad_export = export_receipt.clone();
        bad_export.payload_digest = format!("{digest}ff");
        prop_assert_eq!(
            coord.observe_export(&bad_export, t1),
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );

        // In-transit status transitions from Exported to Stuck past STUCK_THRESHOLD_MS
        let Some(status_exported) = coord.in_transit_status(&entity_ref, t1.saturating_add(STUCK_THRESHOLD_MS)) else {
            return Err(TestCaseError::fail("expected Exported in-transit status"));
        };
        prop_assert_eq!(status_exported.stage, TransitStage::Exported);
        prop_assert!(status_exported.retryable);

        let Some(status_stuck) = coord.in_transit_status(&entity_ref, t1.saturating_add(STUCK_THRESHOLD_MS).saturating_add(1)) else {
            return Err(TestCaseError::fail("expected Stuck in-transit status"));
        };
        prop_assert_eq!(status_stuck.stage, TransitStage::Stuck);

        // Completion before import observation refused
        prop_assert!(matches!(
            coord.complete(&handoff_id),
            Err(CoordinatorError::InvalidTransition(_))
        ));

        let import_receipt = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: initial_owner_epoch,
            new_owner_epoch: initial_owner_epoch.saturating_add(1),
            program_module_hash: module_hash.clone(),
            payload_schema: schema.clone(),
            payload_digest: digest.clone(),
        };

        // Observe import + idempotent retry
        let t2 = t1.saturating_add(dt2);
        prop_assert_eq!(coord.observe_import(&import_receipt, t2), Ok(ObserveOutcome::Appended));
        prop_assert_eq!(
            coord.observe_import(&import_receipt, t2),
            Ok(ObserveOutcome::AlreadyRecorded)
        );
        let Some(status_imported) = coord.in_transit_status(&entity_ref, t2) else {
            return Err(TestCaseError::fail("expected ImportedAwaitingCoordinator status"));
        };
        prop_assert_eq!(status_imported.stage, TransitStage::ImportedAwaitingCoordinator);

        // Complete handoff
        let Ok(done) = coord.complete(&handoff_id) else {
            return Err(TestCaseError::fail("complete failed after import observation"));
        };
        prop_assert_eq!(done.new_owner_epoch, initial_owner_epoch.saturating_add(1));
        prop_assert_eq!(done.new_region_map_epoch, initial_map_epoch.saturating_add(1));
        prop_assert_eq!(
            coord.owner_of(&entity_ref),
            Some(EntityOwner {
                region: target_region,
                owner_epoch: initial_owner_epoch.saturating_add(1),
            })
        );
        prop_assert_eq!(coord.region_map_epoch(), initial_map_epoch.saturating_add(1));
        prop_assert!(coord.active_handoff(&entity_ref).is_none());

        // Reusing a completed handoff_id is refused
        prop_assert!(matches!(
            coord.start_handoff(&handoff_id, &entity_ref, &source_region, &module_hash, &schema, t2),
            Err(CoordinatorError::InvalidTransition(_))
        ));

        // Deterministic journal recovery matches live coordinator state exactly
        let recovered = Coordinator::recover(
            coord.journal().to_vec(),
            initial_map_epoch,
            [(
                entity_ref,
                EntityOwner {
                    region: source_region,
                    owner_epoch: initial_owner_epoch,
                },
            )],
        );
        prop_assert_eq!(recovered, Ok(coord));
    }

    #[test]
    fn cancel_before_dispatch_releases_entity_but_preserves_handoff_id_uniqueness(
        entity_ref in arb_id(),
        source_region in "[a-m][a-z0-9-]{1,10}",
        target_region in "[n-z][a-z0-9-]{1,10}",
        handoff_id in arb_id(),
        next_handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        schema in arb_id(),
        t0 in 1_000_u64..1_000_000,
    ) {
        prop_assume!(handoff_id != next_handoff_id);

        let mut coord = Coordinator::new(0);
        prop_assert!(coord.register_owner(&entity_ref, &source_region, 0).is_ok());
        prop_assert!(
            coord
                .start_handoff(&handoff_id, &entity_ref, &target_region, &module_hash, &schema, t0)
                .is_ok()
        );

        let Some(active) = coord.active_handoff(&entity_ref) else {
            return Err(TestCaseError::fail("active handoff missing after start"));
        };
        prop_assert!(active.is_at_source());
        prop_assert!(active.can_cancel());
        prop_assert!(!active.is_stuck(t0.saturating_add(STUCK_THRESHOLD_MS).saturating_add(10_000)));

        // Cancel refused if source_export_exists == true
        prop_assert_eq!(
            coord.cancel(&handoff_id, "export exists", true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );

        // Cancel succeeds before dispatch when source_export_exists == false
        prop_assert_eq!(coord.cancel(&handoff_id, "operator abort", false), Ok(()));
        prop_assert!(coord.active_handoff(&entity_ref).is_none());

        // Cancelled handoff_id still cannot be reused
        prop_assert!(matches!(
            coord.start_handoff(&handoff_id, &entity_ref, &target_region, &module_hash, &schema, t0),
            Err(CoordinatorError::InvalidTransition(_))
        ));

        // Fresh handoff_id can start cleanly
        prop_assert!(
            coord
                .start_handoff(&next_handoff_id, &entity_ref, &target_region, &module_hash, &schema, t0)
                .is_ok()
        );
        prop_assert_eq!(
            coord.active_handoff(&entity_ref).map(|h| h.stage),
            Some(HandoffStage::Started)
        );
    }

    #[test]
    fn reconcile_never_completes_from_destination_receipt_alone(
        entity_ref in arb_id(),
        source_region in "[a-m][a-z0-9-]{1,10}",
        target_region in "[n-z][a-z0-9-]{1,10}",
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        schema in arb_id(),
        digest in arb_hex_digest(),
        t0 in 1_000_u64..1_000_000,
    ) {
        let mut coord = Coordinator::new(5);
        prop_assert!(coord.register_owner(&entity_ref, &source_region, 3).is_ok());
        prop_assert!(
            coord
                .start_handoff(&handoff_id, &entity_ref, &target_region, &module_hash, &schema, t0)
                .is_ok()
        );

        let import_receipt = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: 3,
            new_owner_epoch: 4,
            program_module_hash: module_hash.clone(),
            payload_schema: schema.clone(),
            payload_digest: digest.clone(),
        };

        // Neither receipt -> AwaitingExport
        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, None, t0.saturating_add(1)),
            Ok(ReconcileOutcome::AwaitingExport)
        );

        // Destination receipt without source receipt -> AwaitingSourceReceipt
        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, Some(&import_receipt), t0.saturating_add(2)),
            Ok(ReconcileOutcome::AwaitingSourceReceipt)
        );

        // Supplying both completes the handoff
        let export_receipt = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref,
            source_region,
            target_region,
            destination_jurisdiction: None,
            prior_owner_epoch: 3,
            program_module_hash: module_hash,
            payload_schema: schema,
            payload_digest: digest,
        };
        let outcome = coord.reconcile(
            &handoff_id,
            Some(&export_receipt),
            Some(&import_receipt),
            t0.saturating_add(3),
        );
        prop_assert!(matches!(outcome, Ok(ReconcileOutcome::Completed(_))));
    }
}
