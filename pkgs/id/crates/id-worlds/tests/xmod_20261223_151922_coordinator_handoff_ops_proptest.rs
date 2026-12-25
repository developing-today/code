//! Cross-module property-based integration tests for `world::coordinator` and
//! `world::handoff_operations` (gated enablement, fail-closed in-transit
//! routing, stale-route epoch bumping, cancellation fencing, receipt
//! reconciliation, and deterministic journal recovery equivalence).
//!
//! Refs #20785
//!
//! ABI scope: Rust host-side property test exercising `world::coordinator`
//! and `world::handoff_operations` in `id-worlds` only; invokes no Wasm32
//! guest exports from `../../../examples/roc-world/ABI.md` (`plaza_*`),
//! `../../../examples/roc-web-wasm/ABI.md` (`web_*`), or
//! `../../../examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, EntityOwner, ExportReceipt, HandoffOperations,
    HandoffStage, ImportReceipt, ObserveOutcome, OperationKind, OpsError, ReconcileOutcome,
    RouteDecision, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

const MODULE_HASH: &str = "mod-hash-v1";
const PAYLOAD_SCHEMA: &str = "entity-payload/v1";

fn id_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

fn export_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
    payload_digest: &str,
) -> ExportReceipt {
    ExportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch,
        program_module_hash: MODULE_HASH.to_owned(),
        payload_schema: PAYLOAD_SCHEMA.to_owned(),
        payload_digest: payload_digest.to_owned(),
    }
}

fn import_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
    new_owner_epoch: u64,
    payload_digest: &str,
) -> ImportReceipt {
    ImportReceipt {
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch,
        new_owner_epoch,
        program_module_hash: MODULE_HASH.to_owned(),
        payload_schema: PAYLOAD_SCHEMA.to_owned(),
        payload_digest: payload_digest.to_owned(),
    }
}

proptest! {
    /// Full lifecycle across `HandoffOperations` and `Coordinator`:
    /// disabled-by-default gate -> Started (serves at source) ->
    /// ExportObserved (both Read and Write fail closed even if gate is
    /// disabled mid-flight) -> ImportObserved -> Completed (old source route
    /// gets StaleRoute with bumped epoch) -> `Coordinator::recover` reproduces
    /// exact state and routing.
    #[test]
    fn full_handoff_lifecycle_routing_and_journal_recovery_equivalence(
        entity_ref in id_strategy(),
        handoff_id in id_strategy(),
        source_region in id_strategy(),
        target_region in id_strategy(),
        digest in id_strategy(),
        initial_map_epoch in 1_u64..10_000,
        initial_owner_epoch in 0_u64..10_000,
        t0 in 1_000_u64..1_000_000,
        export_delay in 0_u64..10_000,
        import_delay in 0_u64..10_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(initial_map_epoch);
        coord
            .register_owner(&entity_ref, &source_region, initial_owner_epoch)
            .unwrap();
        let initial_owners = vec![(
            entity_ref.clone(),
            EntityOwner {
                region: source_region.clone(),
                owner_epoch: initial_owner_epoch,
            },
        )];
        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());

        // Disabled by default: refuses new handoff without journaling.
        prop_assert_eq!(
            ops.begin_handoff(
                &handoff_id,
                &entity_ref,
                &target_region,
                MODULE_HASH,
                PAYLOAD_SCHEMA,
                t0,
            ),
            Err(OpsError::HandoffsDisabled)
        );
        prop_assert!(ops.coordinator().journal().is_empty());

        // Enable and start handoff: still at source before export.
        ops.set_enabled(true);
        ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            t0,
        )
        .unwrap();

        let source_route = ClientRoute {
            region: source_region.clone(),
            owner_epoch: initial_owner_epoch,
        };
        for kind in [OperationKind::Read, OperationKind::Write] {
            prop_assert_eq!(
                ops.route_operation(&entity_ref, Some(&source_route), kind, t0),
                Ok(RouteDecision::Serve {
                    region: source_region.clone(),
                    owner_epoch: initial_owner_epoch,
                })
            );
        }
        let snap_started = ops.ops_snapshot(t0);
        prop_assert_eq!(snap_started.in_transit_count, 0);
        prop_assert_eq!(snap_started.stuck_count, 0);
        prop_assert_eq!(snap_started.entries.len(), 1);
        prop_assert_eq!(snap_started.entries[0].reason, "awaiting_source_export");

        // Dispatch and observe export; disable gate mid-flight and confirm
        // in-transit routing still fails closed for both Read and Write.
        let _permit = ops.mark_export_dispatched(&handoff_id).unwrap();
        let t_export = t0 + export_delay;
        let exp = export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            initial_owner_epoch,
            &digest,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_export(&exp, t_export),
            Ok(ObserveOutcome::Appended)
        );
        ops.set_enabled(false);

        for kind in [OperationKind::Read, OperationKind::Write] {
            let decision = ops
                .route_operation(&entity_ref, Some(&source_route), kind, t_export)
                .unwrap();
            let RouteDecision::InTransit(transit) = decision else {
                return Err(TestCaseError::fail(format!("expected InTransit, got {decision:?}")));
            };
            prop_assert_eq!(transit.stage, TransitStage::Exported);
            prop_assert!(transit.retryable);
        }

        // Observe import and complete.
        let t_import = t_export + import_delay;
        let imp = import_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            initial_owner_epoch,
            initial_owner_epoch + 1,
            &digest,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_import(&imp, t_import),
            Ok(ObserveOutcome::Appended)
        );
        let completion = ops.coordinator_mut().complete(&handoff_id).unwrap();
        prop_assert_eq!(completion.new_owner_epoch, initial_owner_epoch + 1);
        prop_assert_eq!(completion.new_region_map_epoch, initial_map_epoch + 1);

        // Old source route now yields StaleRoute carrying the new owner epoch.
        let stale = ops
            .route_operation(&entity_ref, Some(&source_route), OperationKind::Write, t_import)
            .unwrap();
        let RouteDecision::StaleRoute(info) = stale else {
            return Err(TestCaseError::fail(format!("expected StaleRoute, got {stale:?}")));
        };
        prop_assert_eq!(info.current_region, target_region);
        prop_assert_eq!(info.new_owner_epoch, initial_owner_epoch + 1);
        prop_assert_eq!(info.region_map_epoch, initial_map_epoch + 1);
        prop_assert!(info.retryable);

        // Journal recovery reproduces exact coordinator state and routing.
        let recovered = Coordinator::recover(
            ops.coordinator().journal().to_vec(),
            initial_map_epoch,
            initial_owners,
        )
        .unwrap();
        prop_assert_eq!(&recovered, ops.coordinator());
        let recovered_ops = HandoffOperations::new(recovered);
        prop_assert_eq!(
            recovered_ops.route_operation(&entity_ref, None, OperationKind::Read, t_import),
            ops.route_operation(&entity_ref, None, OperationKind::Read, t_import)
        );
    }

    /// Pre-dispatch cancellation succeeds only when `source_export_exists == false`;
    /// once `mark_export_dispatched` is journaled, cancellation always refuses
    /// with `ExportAlreadyCommitted` and retrying `mark_export_dispatched` is
    /// idempotent without growing the journal.
    #[test]
    fn post_dispatch_cancellation_fence_and_pre_dispatch_cancel_recovery(
        entity_ref in id_strategy(),
        handoff_a in id_strategy(),
        handoff_b in id_strategy(),
        source_region in id_strategy(),
        target_region in id_strategy(),
        t0 in 1_000_u64..100_000,
    ) {
        prop_assume!(source_region != target_region);
        prop_assume!(handoff_a != handoff_b);

        let mut coord = Coordinator::new(1);
        coord.register_owner(&entity_ref, &source_region, 0).unwrap();
        let mut ops = HandoffOperations::with_gate(coord, true);

        ops.begin_handoff(
            &handoff_a,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            t0,
        )
        .unwrap();

        // If source export might exist, cancel refuses.
        prop_assert_eq!(
            ops.coordinator_mut().cancel(&handoff_a, "timeout", true),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
        // Proving no source export exists allows pre-dispatch cancel.
        ops.coordinator_mut()
            .cancel(&handoff_a, "operator-abort", false)
            .unwrap();
        prop_assert!(ops.coordinator().active_handoff(&entity_ref).is_none());

        // Start a second handoff, fence dispatch, and verify cancel refuses.
        ops.begin_handoff(
            &handoff_b,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            t0 + 10,
        )
        .unwrap();
        let permit1 = ops.mark_export_dispatched(&handoff_b).unwrap();
        let journal_len_after_first = ops.coordinator().journal().len();
        let permit2 = ops.mark_export_dispatched(&handoff_b).unwrap();
        prop_assert_eq!(permit1, permit2);
        prop_assert_eq!(ops.coordinator().journal().len(), journal_len_after_first);

        prop_assert_eq!(
            ops.coordinator_mut().cancel(&handoff_b, "too-late", false),
            Err(CoordinatorError::ExportAlreadyCommitted)
        );
    }

    /// Conflicting digests and wrong `new_owner_epoch` values are refused
    /// without mutating the journal or ops snapshot, while identical receipt
    /// redeliveries are idempotent (`AlreadyRecorded`).
    #[test]
    fn digest_conflict_and_epoch_mismatch_refusals_preserve_state(
        entity_ref in id_strategy(),
        handoff_id in id_strategy(),
        source_region in id_strategy(),
        target_region in id_strategy(),
        digest_a in id_strategy(),
        digest_b in id_strategy(),
        owner_epoch in 0_u64..1_000,
        bad_epoch_offset in 2_u64..20,
    ) {
        prop_assume!(source_region != target_region);
        prop_assume!(digest_a != digest_b);

        let mut coord = Coordinator::new(5);
        coord
            .register_owner(&entity_ref, &source_region, owner_epoch)
            .unwrap();
        let mut ops = HandoffOperations::with_gate(coord, true);
        ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            100,
        )
        .unwrap();

        let exp_a = export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            &digest_a,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_export(&exp_a, 110),
            Ok(ObserveOutcome::Appended)
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_export(&exp_a, 120),
            Ok(ObserveOutcome::AlreadyRecorded)
        );

        let before = ops.coordinator().clone();
        let exp_b = export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            &digest_b,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_export(&exp_b, 130),
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );
        prop_assert_eq!(ops.coordinator(), &before);

        let bad_imp_digest = import_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            owner_epoch + 1,
            &digest_b,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_import(&bad_imp_digest, 140),
            Err(CoordinatorError::DigestConflict {
                handoff_id: handoff_id.clone(),
            })
        );
        prop_assert_eq!(ops.coordinator(), &before);

        let bad_imp_epoch = import_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            owner_epoch + bad_epoch_offset,
            &digest_a,
        );
        prop_assert_eq!(
            ops.coordinator_mut().observe_import(&bad_imp_epoch, 150),
            Err(CoordinatorError::ReceiptMismatch("new_owner_epoch"))
        );
        prop_assert_eq!(ops.coordinator(), &before);
    }

    /// Reconciliation never infers completion from a destination import receipt
    /// alone (`AwaitingSourceReceipt`), and completes deterministically once
    /// both matching receipts are present.
    #[test]
    fn reconcile_never_completes_from_destination_receipt_alone(
        entity_ref in id_strategy(),
        handoff_id in id_strategy(),
        source_region in id_strategy(),
        target_region in id_strategy(),
        digest in id_strategy(),
        owner_epoch in 0_u64..1_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(2);
        coord
            .register_owner(&entity_ref, &source_region, owner_epoch)
            .unwrap();
        let mut ops = HandoffOperations::with_gate(coord, true);
        ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            500,
        )
        .unwrap();

        let exp = export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            &digest,
        );
        let imp = import_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            owner_epoch,
            owner_epoch + 1,
            &digest,
        );

        prop_assert_eq!(
            ops.coordinator_mut().reconcile(&handoff_id, None, Some(&imp), 510),
            Ok(ReconcileOutcome::AwaitingSourceReceipt)
        );
        prop_assert_eq!(
            ops.coordinator().owner_of(&entity_ref),
            Some(EntityOwner {
                region: source_region.clone(),
                owner_epoch,
            })
        );

        let outcome = ops
            .coordinator_mut()
            .reconcile(&handoff_id, Some(&exp), Some(&imp), 520)
            .unwrap();
        let ReconcileOutcome::Completed(done) = outcome else {
            return Err(TestCaseError::fail(format!("expected Completed, got {outcome:?}")));
        };
        prop_assert_eq!(done.target_region, target_region);
        prop_assert_eq!(done.new_owner_epoch, owner_epoch + 1);
    }

    /// `ops_snapshot` classifies an exported handoff as `stuck` if and only if
    /// `now_ms - last_progress_at > STUCK_THRESHOLD_MS` and never mutates
    /// coordinator state.
    #[test]
    fn stuck_threshold_boundary_classification_is_purely_observational(
        entity_ref in id_strategy(),
        handoff_id in id_strategy(),
        source_region in id_strategy(),
        target_region in id_strategy(),
        digest in id_strategy(),
        export_at in 1_000_u64..100_000,
        delta_ms in 0_u64..=(STUCK_THRESHOLD_MS * 2),
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(1);
        coord.register_owner(&entity_ref, &source_region, 0).unwrap();
        let mut ops = HandoffOperations::with_gate(coord, true);
        ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            export_at,
        )
        .unwrap();
        let exp = export_receipt(
            &handoff_id,
            &entity_ref,
            &source_region,
            &target_region,
            0,
            &digest,
        );
        ops.coordinator_mut().observe_export(&exp, export_at).unwrap();

        let before = ops.coordinator().clone();
        let now_ms = export_at + delta_ms;
        let snap = ops.ops_snapshot(now_ms);
        let expected_stuck = delta_ms > STUCK_THRESHOLD_MS;

        prop_assert_eq!(snap.in_transit_count, 1);
        prop_assert_eq!(snap.stuck_count, usize::from(expected_stuck));
        prop_assert_eq!(snap.entries.len(), 1);
        prop_assert_eq!(snap.entries[0].stage, HandoffStage::ExportObserved);
        prop_assert_eq!(snap.entries[0].stuck, expected_stuck);
        prop_assert_eq!(
            snap.entries[0].reason,
            if expected_stuck {
                "stuck_no_progress_over_threshold"
            } else {
                "awaiting_destination_import"
            }
        );
        prop_assert_eq!(ops.coordinator(), &before);
    }
}
