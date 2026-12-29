//! Property-based audit tests for `id_worlds::world::handoff_operations`.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/handoff_operations.rs`.
//! Run: `gemini-id-worlds-audit-20261227-173358` (Refs #20785).

use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, ExportReceipt, HandoffOperations, HandoffStage,
    OperationKind, OpsError, RouteDecision, STUCK_THRESHOLD_MS,
};
use proptest::prelude::*;

const MODULE_HASH: &str = "module-hash-audit-173358";
const PAYLOAD_SCHEMA: &str = "entity-payload/v1";
const PAYLOAD_DIGEST: &str = "digest-audit-173358";

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
}

fn kind_strategy() -> impl Strategy<Value = OperationKind> {
    prop_oneof![Just(OperationKind::Read), Just(OperationKind::Write)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_default_gate_is_disabled_and_refuses_begin_without_mutating_coordinator(
        entity_ref in ident_strategy(),
        source_region in ident_strategy(),
        target_region in ident_strategy(),
        handoff_id in ident_strategy(),
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        requested_at in 1_000u64..100_000u64,
    ) {
        prop_assume!(source_region != target_region);
        let mut coordinator = Coordinator::new(region_map_epoch);
        if let Err(err) = coordinator.register_owner(&entity_ref, &source_region, owner_epoch) {
            return Err(TestCaseError::fail(format!("register_owner failed: {err}")));
        }

        let mut ops = HandoffOperations::new(coordinator);
        prop_assert!(!ops.handoffs_enabled());
        let journal_before = ops.coordinator().journal().to_vec();

        let err = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            requested_at,
        );
        prop_assert_eq!(err, Err(OpsError::HandoffsDisabled));
        prop_assert_eq!(ops.coordinator().journal(), journal_before.as_slice());
        prop_assert!(ops.coordinator().active_handoff(&entity_ref).is_none());

        let snap = ops.ops_snapshot(requested_at);
        prop_assert!(!snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap.in_transit_count, 0);
        prop_assert_eq!(snap.stuck_count, 0);
        prop_assert!(snap.entries.is_empty());
    }

    #[test]
    fn prop_route_operation_enforces_stale_route_and_unknown_entity_fail_closed(
        entity_ref in ident_strategy(),
        unknown_ref in ident_strategy(),
        source_region in ident_strategy(),
        stale_region in ident_strategy(),
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        stale_epoch in 1u64..1_000u64,
        kind in kind_strategy(),
        now_ms in 1_000u64..100_000u64,
    ) {
        prop_assume!(entity_ref != unknown_ref);
        prop_assume!(stale_region != source_region || stale_epoch != owner_epoch);

        let mut coordinator = Coordinator::new(region_map_epoch);
        if let Err(err) = coordinator.register_owner(&entity_ref, &source_region, owner_epoch) {
            return Err(TestCaseError::fail(format!("register_owner failed: {err}")));
        }
        let ops = HandoffOperations::new(coordinator);

        // Unknown entity fails closed with UnknownEntity.
        let unknown_res = ops.route_operation(&unknown_ref, None, kind, now_ms);
        prop_assert_eq!(
            unknown_res,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(unknown_ref)))
        );

        // Exact presented route serves at the owner.
        let matching = ClientRoute {
            region: source_region.clone(),
            owner_epoch,
        };
        let served = match ops.route_operation(&entity_ref, Some(&matching), kind, now_ms) {
            Ok(decision) => decision,
            Err(err) => return Err(TestCaseError::fail(format!("matching route failed: {err}"))),
        };
        prop_assert_eq!(
            served,
            RouteDecision::Serve {
                region: source_region.clone(),
                owner_epoch,
            }
        );

        // Mismatched region or epoch returns retryable StaleRoute with current owner details.
        let stale = ClientRoute {
            region: stale_region.clone(),
            owner_epoch: stale_epoch,
        };
        let stale_decision = match ops.route_operation(&entity_ref, Some(&stale), kind, now_ms) {
            Ok(decision) => decision,
            Err(err) => return Err(TestCaseError::fail(format!("stale route failed: {err}"))),
        };
        match stale_decision {
            RouteDecision::StaleRoute(info) => {
                prop_assert_eq!(info.entity_ref, entity_ref);
                prop_assert_eq!(info.presented_region, stale_region);
                prop_assert_eq!(info.presented_owner_epoch, stale_epoch);
                prop_assert_eq!(info.current_region, source_region);
                prop_assert_eq!(info.new_owner_epoch, owner_epoch);
                prop_assert_eq!(info.region_map_epoch, region_map_epoch);
                prop_assert!(info.retryable);
            }
            other => return Err(TestCaseError::fail(format!("expected StaleRoute, got {other:?}"))),
        }
    }

    #[test]
    fn prop_in_transit_fails_closed_for_reads_and_writes_even_after_gate_disabled(
        entity_ref in ident_strategy(),
        source_region in ident_strategy(),
        target_region in ident_strategy(),
        handoff_id in ident_strategy(),
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        requested_at in 1_000u64..50_000u64,
        export_delay in 1u64..5_000u64,
        extra_elapsed in 0u64..(STUCK_THRESHOLD_MS.saturating_mul(2)),
    ) {
        prop_assume!(source_region != target_region);
        let mut coordinator = Coordinator::new(region_map_epoch);
        if let Err(err) = coordinator.register_owner(&entity_ref, &source_region, owner_epoch) {
            return Err(TestCaseError::fail(format!("register_owner failed: {err}")));
        }

        let mut ops = HandoffOperations::with_gate(coordinator, true);
        if let Err(err) = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            requested_at,
        ) {
            return Err(TestCaseError::fail(format!("begin_handoff failed: {err}")));
        }

        // Before export is observed, entity is still served at source and not in transit.
        prop_assert!(ops.in_transit_status(&entity_ref, requested_at).is_none());
        let pre_snap = ops.ops_snapshot(requested_at);
        prop_assert_eq!(pre_snap.in_transit_count, 0);
        prop_assert_eq!(pre_snap.entries.len(), 1);
        prop_assert_eq!(pre_snap.entries[0].stage, HandoffStage::Started);
        prop_assert_eq!(pre_snap.entries[0].reason, "awaiting_source_export");

        // Observe export receipt, then disable the gate.
        let export_at = requested_at.saturating_add(export_delay);
        let receipt = ExportReceipt {
            destination_jurisdiction: None,
            handoff_id: handoff_id.clone(),
            entity_ref: entity_ref.clone(),
            source_region: source_region.clone(),
            target_region: target_region.clone(),
            prior_owner_epoch: owner_epoch,
            program_module_hash: MODULE_HASH.to_owned(),
            payload_schema: PAYLOAD_SCHEMA.to_owned(),
            payload_digest: PAYLOAD_DIGEST.to_owned(),
        };
        if let Err(err) = ops.coordinator_mut().observe_export(&receipt, export_at) {
            return Err(TestCaseError::fail(format!("observe_export failed: {err}")));
        }
        ops.set_enabled(false);

        let probe_at = export_at.saturating_add(extra_elapsed);
        prop_assert!(ops.in_transit_status(&entity_ref, probe_at).is_some());

        // Both reads and writes fail closed with RouteDecision::InTransit.
        for kind in [OperationKind::Read, OperationKind::Write] {
            let decision = match ops.route_operation(&entity_ref, None, kind, probe_at) {
                Ok(decision) => decision,
                Err(err) => return Err(TestCaseError::fail(format!("route_operation failed: {err}"))),
            };
            prop_assert!(matches!(decision, RouteDecision::InTransit(_)));
        }

        // Snapshot reports exact age, progress age, stuck classification, and reason.
        let snap = ops.ops_snapshot(probe_at);
        prop_assert!(!snap.handoffs_enabled);
        prop_assert_eq!(snap.in_transit_count, 1);
        prop_assert_eq!(snap.entries.len(), 1);
        let row = &snap.entries[0];
        prop_assert_eq!(row.stage, HandoffStage::ExportObserved);
        prop_assert_eq!(row.age_ms, probe_at.saturating_sub(requested_at));
        prop_assert_eq!(row.since_last_progress_ms, extra_elapsed);
        let expected_stuck = extra_elapsed >= STUCK_THRESHOLD_MS;
        prop_assert_eq!(row.stuck, expected_stuck);
        prop_assert_eq!(snap.stuck_count, usize::from(expected_stuck));
        if expected_stuck {
            prop_assert_eq!(row.reason, "stuck_no_progress_over_threshold");
        } else {
            prop_assert_eq!(row.reason, "awaiting_destination_import");
        }
    }
}
