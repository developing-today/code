//! Property-based audit tests for `id_worlds::world` coordinator state machine
//! (`Coordinator`, `ActiveHandoff`, `ExportReceipt`, `ImportReceipt`,
//! `ObserveOutcome`, `ReconcileOutcome`, `CoordinatorError`).
//!
//! Covers end-to-end handoff lifecycle + deterministic journal recovery,
//! per-entity serialization and ID uniqueness, pre/post-dispatch cancellation
//! fencing, receipt mismatch and digest conflict fail-closed guarantees,
//! reconciliation without single-sided completion, and stuck-threshold boundaries
//! (Refs #20785).

use id_worlds::world::{
    Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffStage, ImportReceipt,
    ObserveOutcome, ReconcileOutcome, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{3,16}"
}

fn make_receipts(
    handoff_id: &str,
    entity_ref: &str,
    src: &str,
    dst: &str,
    prior_epoch: u64,
    module_hash: &str,
    schema: &str,
    digest: &str,
) -> (ExportReceipt, ImportReceipt) {
    let exp = ExportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: src.to_owned(),
        target_region: dst.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch: prior_epoch,
        program_module_hash: module_hash.to_owned(),
        payload_schema: schema.to_owned(),
        payload_digest: digest.to_owned(),
    };
    let imp = ImportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: src.to_owned(),
        target_region: dst.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch: prior_epoch,
        new_owner_epoch: prior_epoch + 1,
        program_module_hash: module_hash.to_owned(),
        payload_schema: schema.to_owned(),
        payload_digest: digest.to_owned(),
    };
    (exp, imp)
}

proptest! {
    #[test]
    fn full_lifecycle_is_idempotent_and_recovers_identically(
        entity in arb_id(),
        handoff_id in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        init_map_epoch in 0u64..1_000_000,
        init_owner_epoch in 0u64..1_000_000,
        t0 in 1_000u64..1_000_000,
        digest in "[0-9a-f]{16}",
    ) {
        prop_assume!(src != dst);

        let mut coord = Coordinator::new(init_map_epoch);
        prop_assert_eq!(coord.register_owner(&entity, &src, init_owner_epoch), Ok(()));
        let initial_owners = vec![(
            entity.clone(),
            EntityOwner {
                region: src.clone(),
                owner_epoch: init_owner_epoch,
            },
        )];

        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity, &dst, "mod-hash-1", "schema-v1", t0),
            Ok(())
        );
        prop_assert_eq!(coord.in_transit_status(&entity, t0), None);

        let permit_res = coord.mark_export_dispatched(&handoff_id);
        prop_assert!(permit_res.is_ok());
        // Retrying mark_export_dispatched is idempotent.
        let permit_retry = coord.mark_export_dispatched(&handoff_id);
        prop_assert_eq!(permit_retry, permit_res);

        let (exp, imp) = make_receipts(
            &handoff_id,
            &entity,
            &src,
            &dst,
            init_owner_epoch,
            "mod-hash-1",
            "schema-v1",
            &digest,
        );

        prop_assert_eq!(
            coord.observe_export(&exp, t0.saturating_add(10)),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            coord.observe_export(&exp, t0.saturating_add(20)),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        prop_assert_eq!(
            coord.observe_import(&imp, t0.saturating_add(30)),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            coord.observe_import(&imp, t0.saturating_add(40)),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        let completion = coord.complete(&handoff_id);
        prop_assert!(completion.is_ok());
        if let Ok(done) = completion {
            prop_assert_eq!(done.entity_ref, entity.clone());
            prop_assert_eq!(done.source_region, src);
            prop_assert_eq!(done.target_region, dst.clone());
            prop_assert_eq!(done.new_owner_epoch, init_owner_epoch + 1);
            prop_assert_eq!(done.new_region_map_epoch, init_map_epoch + 1);
            prop_assert_eq!(done.payload_digest, digest);
        }

        prop_assert_eq!(coord.region_map_epoch(), init_map_epoch + 1);
        prop_assert_eq!(
            coord.owner_of(&entity),
            Some(EntityOwner {
                region: dst,
                owner_epoch: init_owner_epoch + 1,
            })
        );
        prop_assert_eq!(coord.active_handoff(&entity), None);
        prop_assert_eq!(coord.in_transit_status(&entity, t0.saturating_add(50)), None);

        let recovered = Coordinator::recover(
            coord.journal().to_vec(),
            init_map_epoch,
            initial_owners,
        );
        prop_assert_eq!(recovered, Ok(coord));
    }

    #[test]
    fn same_region_and_duplicate_active_handoffs_fail_without_mutation(
        entity in arb_id(),
        h1 in arb_id(),
        h2 in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        t0 in 1_000u64..100_000,
    ) {
        prop_assume!(src != dst);
        prop_assume!(h1 != h2);

        let mut coord = Coordinator::new(1);
        prop_assert_eq!(coord.register_owner(&entity, &src, 0), Ok(()));

        let before_same = coord.clone();
        prop_assert_eq!(
            coord.start_handoff(&h1, &entity, &src, "mod-1", "v1", t0),
            Err(CoordinatorError::SameRegion)
        );
        prop_assert_eq!(&coord, &before_same);

        prop_assert_eq!(
            coord.start_handoff(&h1, &entity, &dst, "mod-1", "v1", t0),
            Ok(())
        );
        let before_dup = coord.clone();
        prop_assert_eq!(
            coord.start_handoff(&h2, &entity, &dst, "mod-1", "v1", t0.saturating_add(1)),
            Err(CoordinatorError::HandoffAlreadyActive(entity.clone()))
        );
        prop_assert_eq!(coord, before_dup);
    }

    #[test]
    fn cancel_succeeds_before_dispatch_and_is_fenced_after_dispatch(
        entity in arb_id(),
        h1 in arb_id(),
        h2 in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        t0 in 1_000u64..100_000,
    ) {
        prop_assume!(src != dst);
        prop_assume!(h1 != h2);

        let mut coord = Coordinator::new(5);
        prop_assert_eq!(coord.register_owner(&entity, &src, 2), Ok(()));
        prop_assert_eq!(
            coord.start_handoff(&h1, &entity, &dst, "mod-1", "v1", t0),
            Ok(())
        );

        // Before dispatch: at_source & can_cancel; source_export_exists=true must refuse.
        if let Some(active) = coord.active_handoff(&entity) {
            prop_assert!(active.is_at_source());
            prop_assert!(active.can_cancel());
        }
        prop_assert_eq!(
            coord.cancel(&h1, "operator abort", true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
        prop_assert_eq!(coord.cancel(&h1, "operator abort", false), Ok(()));
        prop_assert_eq!(coord.active_handoff(&entity), None);
        prop_assert_eq!(
            coord.owner_of(&entity),
            Some(EntityOwner {
                region: src.clone(),
                owner_epoch: 2,
            })
        );

        // Reusing a cancelled handoff ID must be rejected.
        prop_assert!(coord.start_handoff(&h1, &entity, &dst, "mod-1", "v1", t0 + 10).is_err());

        // Start a second handoff and mark export dispatched -> cancellation fenced.
        prop_assert_eq!(
            coord.start_handoff(&h2, &entity, &dst, "mod-1", "v1", t0 + 20),
            Ok(())
        );
        let permit = coord.mark_export_dispatched(&h2);
        prop_assert!(permit.is_ok());
        if let Some(active) = coord.active_handoff(&entity) {
            prop_assert!(active.is_at_source());
            prop_assert!(!active.can_cancel());
        }
        let fenced_snapshot = coord.clone();
        prop_assert_eq!(
            coord.cancel(&h2, "too late", false),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
        prop_assert_eq!(coord, fenced_snapshot);
    }

    #[test]
    fn digest_conflict_and_receipt_mismatch_leave_state_unchanged(
        entity in arb_id(),
        handoff_id in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        d1 in "[0-9a-f]{16}",
        d2 in "[0-9a-f]{16}",
    ) {
        prop_assume!(src != dst);
        prop_assume!(d1 != d2);

        let mut coord = Coordinator::new(0);
        prop_assert_eq!(coord.register_owner(&entity, &src, 0), Ok(()));
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity, &dst, "mod-a", "schema-a", 100),
            Ok(())
        );
        let (exp, mut imp) = make_receipts(
            &handoff_id,
            &entity,
            &src,
            &dst,
            0,
            "mod-a",
            "schema-a",
            &d1,
        );

        // Mismatched schema on export fails closed.
        let mut bad_exp = exp.clone();
        bad_exp.payload_schema = "wrong-schema".to_owned();
        let before_bad_exp = coord.clone();
        prop_assert_eq!(
            coord.observe_export(&bad_exp, 110),
            Err(CoordinatorError::ReceiptMismatch("payload_schema"))
        );
        prop_assert_eq!(&coord, &before_bad_exp);

        // Observe valid export, then send conflicting digest on import.
        prop_assert_eq!(coord.observe_export(&exp, 120), Ok(ObserveOutcome::Appended));
        imp.payload_digest = d2;
        let before_conflict = coord.clone();
        prop_assert_eq!(
            coord.observe_import(&imp, 130),
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );
        prop_assert_eq!(coord, before_conflict);
    }

    #[test]
    fn reconcile_never_completes_from_destination_alone_and_completes_with_pair(
        entity in arb_id(),
        handoff_id in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        digest in "[0-9a-f]{16}",
    ) {
        prop_assume!(src != dst);

        let mut coord = Coordinator::new(10);
        prop_assert_eq!(coord.register_owner(&entity, &src, 3), Ok(()));
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity, &dst, "mod-x", "schema-x", 500),
            Ok(())
        );
        let (exp, imp) = make_receipts(
            &handoff_id,
            &entity,
            &src,
            &dst,
            3,
            "mod-x",
            "schema-x",
            &digest,
        );

        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, None, 510),
            Ok(ReconcileOutcome::AwaitingExport)
        );
        prop_assert_eq!(
            coord.reconcile(&handoff_id, None, Some(&imp), 520),
            Ok(ReconcileOutcome::AwaitingSourceReceipt)
        );
        prop_assert_eq!(
            coord.owner_of(&entity),
            Some(EntityOwner {
                region: src.clone(),
                owner_epoch: 3,
            })
        );

        prop_assert_eq!(
            coord.reconcile(&handoff_id, Some(&exp), None, 530),
            Ok(ReconcileOutcome::AwaitingImport)
        );
        let completed = coord.reconcile(&handoff_id, Some(&exp), Some(&imp), 540);
        prop_assert!(matches!(completed, Ok(ReconcileOutcome::Completed(_))));
        prop_assert_eq!(
            coord.owner_of(&entity),
            Some(EntityOwner {
                region: dst,
                owner_epoch: 4,
            })
        );
    }

    #[test]
    fn in_transit_status_respects_stuck_threshold_boundary(
        entity in arb_id(),
        handoff_id in arb_id(),
        src in arb_id(),
        dst in arb_id(),
        t_export in 1_000u64..1_000_000,
        delta_ok in 0u64..=STUCK_THRESHOLD_MS,
        delta_over in 1u64..120_000,
    ) {
        prop_assume!(src != dst);

        let mut coord = Coordinator::new(0);
        prop_assert_eq!(coord.register_owner(&entity, &src, 0), Ok(()));
        prop_assert_eq!(
            coord.start_handoff(&handoff_id, &entity, &dst, "mod-1", "schema-1", t_export),
            Ok(())
        );
        let (exp, imp) = make_receipts(
            &handoff_id,
            &entity,
            &src,
            &dst,
            0,
            "mod-1",
            "schema-1",
            "0123456789abcdef",
        );

        prop_assert_eq!(coord.observe_export(&exp, t_export), Ok(ObserveOutcome::Appended));
        if let Some(active) = coord.active_handoff(&entity) {
            prop_assert_eq!(active.stage, HandoffStage::ExportObserved);
            prop_assert!(!active.is_stuck(t_export.saturating_add(delta_ok)));
            prop_assert!(active.is_stuck(t_export.saturating_add(STUCK_THRESHOLD_MS).saturating_add(delta_over)));
        }

        let exported_status = coord.in_transit_status(&entity, t_export.saturating_add(delta_ok));
        prop_assert!(exported_status.is_some());
        if let Some(st) = exported_status {
            prop_assert_eq!(st.stage, TransitStage::Exported);
            prop_assert!(st.retryable);
        }

        let stuck_status = coord.in_transit_status(
            &entity,
            t_export.saturating_add(STUCK_THRESHOLD_MS).saturating_add(delta_over),
        );
        prop_assert!(stuck_status.is_some());
        if let Some(st) = stuck_status {
            prop_assert_eq!(st.stage, TransitStage::Stuck);
            prop_assert!(st.retryable);
        }

        let t_import = t_export.saturating_add(50);
        prop_assert_eq!(coord.observe_import(&imp, t_import), Ok(ObserveOutcome::Appended));
        let imported_status = coord.in_transit_status(&entity, t_import.saturating_add(delta_ok));
        prop_assert!(imported_status.is_some());
        if let Some(st) = imported_status {
            prop_assert_eq!(st.stage, TransitStage::ImportedAwaitingCoordinator);
            prop_assert!(st.retryable);
        }
    }
}
