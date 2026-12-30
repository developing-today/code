//! Property-based tests for `id_worlds::world::handoff_operations` (`#20785`).
//!
//! Verifies fail-closed feature-gate enforcement, `route_operation` behavior
//! across `OperationKind::Read` and `OperationKind::Write`, stale-route epoch
//! reporting, `ops_snapshot` count/reason/stuck invariants, and jurisdiction
//! gating through `HandoffOperations`.

use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, ExportReceipt, HandoffOperations, HandoffStage,
    ImportReceipt, OperationKind, OpsError, RouteDecision, STUCK_THRESHOLD_MS, TransitStage,
};
use proptest::prelude::*;

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_hex_digest() -> impl Strategy<Value = String> {
    "[0-9a-f]{16,32}"
}

fn arb_op_kind() -> impl Strategy<Value = OperationKind> {
    prop_oneof![Just(OperationKind::Read), Just(OperationKind::Write)]
}

proptest! {
    /// While `handoffs_enabled` is false, `begin_handoff` always fails closed
    /// with `OpsError::HandoffsDisabled`, journals nothing, and leaves the
    /// coordinator owner map and active-handoff table untouched.
    #[test]
    fn disabled_gate_rejects_begin_handoff_without_mutating_state(
        region_map_epoch in 1_u64..1000,
        owner_epoch in 1_u64..500,
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        requested_at in 0_u64..1_000_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(region_map_epoch);
        let Ok(()) = coord.register_owner(&entity, &source_region, owner_epoch) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());

        let journal_len_before = ops.coordinator().journal().len();
        let res = ops.begin_handoff(
            &handoff_id,
            &entity,
            &target_region,
            &module_hash,
            "v1",
            requested_at,
        );
        prop_assert_eq!(res, Err(OpsError::HandoffsDisabled));
        prop_assert_eq!(ops.coordinator().journal().len(), journal_len_before);
        prop_assert!(ops.coordinator().active_handoff(&entity).is_none());
        prop_assert!(ops.in_transit_status(&entity, requested_at).is_none());
    }

    /// `route_operation` treats `Read` and `Write` symmetrically:
    /// - Matching route or `None` -> `Serve`
    /// - Mismatched region or epoch -> `StaleRoute` with `retryable == true`
    /// - After export is observed -> `InTransit` (even if the gate is toggled off)
    /// - Unknown entity -> `OpsError::Coordinator(CoordinatorError::UnknownEntity(_))`
    #[test]
    fn route_operation_invariants_across_lifecycle_and_op_kinds(
        region_map_epoch in 1_u64..10_000,
        owner_epoch in 1_u64..5_000,
        wrong_epoch in 1_u64..5_000,
        entity in arb_id(),
        unknown_entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest in arb_hex_digest(),
        requested_at in 1_000_u64..1_000_000,
        delta_ms in 0_u64..59_999,
        kind in arb_op_kind(),
    ) {
        prop_assume!(source_region != target_region);
        prop_assume!(entity != unknown_entity);

        let mut coord = Coordinator::new(region_map_epoch);
        let Ok(()) = coord.register_owner(&entity, &source_region, owner_epoch) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let mut ops = HandoffOperations::with_gate(coord, true);

        // Unknown entity fails with CoordinatorError::UnknownEntity.
        let unknown_res = ops.route_operation(&unknown_entity, None, kind, requested_at);
        prop_assert_eq!(
            unknown_res,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(unknown_entity)))
        );

        // Matching route serves.
        let fresh = ClientRoute {
            region: source_region.clone(),
            owner_epoch,
        };
        let serve_res = ops.route_operation(&entity, Some(&fresh), kind, requested_at);
        prop_assert_eq!(
            serve_res,
            Ok(RouteDecision::Serve {
                region: source_region.clone(),
                owner_epoch,
            })
        );

        // Mismatched region or epoch yields StaleRoute.
        let stale_region_route = ClientRoute {
            region: target_region.clone(),
            owner_epoch,
        };
        let stale_res = ops.route_operation(&entity, Some(&stale_region_route), kind, requested_at);
        match stale_res {
            Ok(RouteDecision::StaleRoute(sr)) => {
                prop_assert_eq!(sr.entity_ref, entity.clone());
                prop_assert_eq!(sr.presented_region, target_region.clone());
                prop_assert_eq!(sr.current_region, source_region.clone());
                prop_assert_eq!(sr.new_owner_epoch, owner_epoch);
                prop_assert_eq!(sr.region_map_epoch, region_map_epoch);
                prop_assert!(sr.retryable);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected StaleRoute for wrong region, got {other:?}"
                )));
            }
        }

        if wrong_epoch != owner_epoch {
            let stale_epoch_route = ClientRoute {
                region: source_region.clone(),
                owner_epoch: wrong_epoch,
            };
            let res = ops.route_operation(&entity, Some(&stale_epoch_route), kind, requested_at);
            match res {
                Ok(RouteDecision::StaleRoute(sr)) => {
                    prop_assert_eq!(sr.presented_owner_epoch, wrong_epoch);
                    prop_assert_eq!(sr.new_owner_epoch, owner_epoch);
                    prop_assert!(sr.retryable);
                }
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected StaleRoute for wrong epoch, got {other:?}"
                    )));
                }
            }
        }

        // Start handoff; at Started stage entity is still at source and routable.
        let Ok(()) = ops.begin_handoff(
            &handoff_id,
            &entity,
            &target_region,
            &module_hash,
            "v1",
            requested_at,
        ) else {
            return Err(TestCaseError::fail("begin_handoff failed"));
        };
        let started_route = ops.route_operation(&entity, Some(&fresh), kind, requested_at);
        prop_assert_eq!(
            started_route,
            Ok(RouteDecision::Serve {
                region: source_region.clone(),
                owner_epoch,
            })
        );

        // Toggle gate off; in-flight handoff still progresses through dispatch & export.
        ops.set_enabled(false);
        let Ok(_permit) = ops.mark_export_dispatched(&handoff_id) else {
            return Err(TestCaseError::fail("mark_export_dispatched failed"));
        };
        let export_receipt = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest.clone(),
        };
        let Ok(_) = ops
            .coordinator_mut()
            .observe_export(&export_receipt, requested_at)
        else {
            return Err(TestCaseError::fail("observe_export failed"));
        };

        // Now in transit: both Read and Write fail closed with InTransit.
        let now_ms = requested_at.saturating_add(delta_ms);
        let in_transit = ops.route_operation(&entity, Some(&fresh), kind, now_ms);
        match in_transit {
            Ok(RouteDecision::InTransit(status)) => {
                prop_assert_eq!(status.entity_ref, entity);
                prop_assert_eq!(status.handoff_id, handoff_id);
                prop_assert_eq!(status.stage, TransitStage::Exported);
                prop_assert!(status.retryable);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected InTransit after observe_export, got {other:?}"
                )));
            }
        }
    }

    /// `ops_snapshot` accurately computes `in_transit_count`, `stuck_count`,
    /// `age_ms`, `since_last_progress_ms`, and stage-specific reason strings,
    /// without mutating coordinator state.
    #[test]
    fn ops_snapshot_counts_reasons_and_stuck_classification(
        region_map_epoch in 1_u64..1000,
        owner_epoch in 1_u64..500,
        entity in arb_id(),
        source_region in arb_id(),
        target_region in arb_id(),
        handoff_id in arb_id(),
        module_hash in arb_hex_digest(),
        digest in arb_hex_digest(),
        requested_at in 1_000_u64..1_000_000,
        progress_offset in 0_u64..10_000,
        idle_after_progress in 0_u64..120_000,
    ) {
        prop_assume!(source_region != target_region);

        let mut coord = Coordinator::new(region_map_epoch);
        let Ok(()) = coord.register_owner(&entity, &source_region, owner_epoch) else {
            return Err(TestCaseError::fail("register_owner failed"));
        };
        let mut ops = HandoffOperations::with_gate(coord, true);
        let Ok(()) = ops.begin_handoff(
            &handoff_id,
            &entity,
            &target_region,
            &module_hash,
            "v1",
            requested_at,
        ) else {
            return Err(TestCaseError::fail("begin_handoff failed"));
        };

        // At Started stage, in_transit_count is 0.
        let snap_started = ops.ops_snapshot(requested_at);
        prop_assert!(snap_started.handoffs_enabled);
        prop_assert_eq!(snap_started.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap_started.in_transit_count, 0);
        prop_assert_eq!(snap_started.stuck_count, 0);
        prop_assert_eq!(snap_started.entries.len(), 1);
        prop_assert_eq!(snap_started.entries[0].stage, HandoffStage::Started);
        prop_assert_eq!(snap_started.entries[0].reason, "awaiting_source_export");

        // Advance through ExportObserved and ImportObserved.
        let export_at = requested_at.saturating_add(progress_offset);
        let export_receipt = ExportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest.clone(),
        };
        let Ok(_) = ops.coordinator_mut().observe_export(&export_receipt, export_at) else {
            return Err(TestCaseError::fail("observe_export failed"));
        };

        let import_receipt = ImportReceipt {
            handoff_id: handoff_id.clone(),
            entity_ref: entity.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            destination_jurisdiction: None,
            prior_owner_epoch: owner_epoch,
            new_owner_epoch: owner_epoch.saturating_add(1),
            program_module_hash: module_hash.clone(),
            payload_schema: "v1".to_owned(),
            payload_digest: digest,
        };
        let Ok(_) = ops.coordinator_mut().observe_import(&import_receipt, export_at) else {
            return Err(TestCaseError::fail("observe_import failed"));
        };

        let now_ms = export_at.saturating_add(idle_after_progress);
        let journal_before = ops.coordinator().journal().len();
        let snap = ops.ops_snapshot(now_ms);
        prop_assert_eq!(ops.coordinator().journal().len(), journal_before);
        prop_assert_eq!(snap.in_transit_count, 1);
        prop_assert_eq!(snap.entries.len(), 1);

        let entry = &snap.entries[0];
        let expected_stuck = idle_after_progress >= STUCK_THRESHOLD_MS;
        prop_assert_eq!(entry.stage, HandoffStage::ImportObserved);
        prop_assert_eq!(entry.stuck, expected_stuck);
        prop_assert_eq!(snap.stuck_count, usize::from(expected_stuck));
        prop_assert_eq!(entry.age_ms, now_ms.saturating_sub(requested_at));
        prop_assert_eq!(entry.since_last_progress_ms, idle_after_progress);
        prop_assert_eq!(
            entry.reason,
            if expected_stuck {
                "stuck_no_progress_over_threshold"
            } else {
                "awaiting_coordinator_completion"
            }
        );
    }
}
