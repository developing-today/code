//! Property-based tests for `id_worlds::world::handoff_operations`
//! feature-gate, fail-closed client routing, and age/reason observability
//! invariants (Refs #20785).

use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, ExportReceipt, HandoffOperations, HandoffStage,
    ImportReceipt, OperationKind, OpsError, RouteDecision, STUCK_THRESHOLD_MS,
};
use proptest::prelude::*;

const MODULE_HASH: &str = "mod-hash-proptest";
const PAYLOAD_SCHEMA: &str = "entity-payload/v1";
const PAYLOAD_DIGEST: &str = "digest-proptest";

fn arb_op_kind() -> impl Strategy<Value = OperationKind> {
    prop_oneof![Just(OperationKind::Read), Just(OperationKind::Write)]
}

fn arb_ident(prefix: &'static str) -> impl Strategy<Value = String> {
    (1u32..=9999).prop_map(move |n| format!("{prefix}-{n}"))
}

fn make_export_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
) -> ExportReceipt {
    ExportReceipt {
        destination_jurisdiction: None,
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        prior_owner_epoch,
        program_module_hash: MODULE_HASH.to_owned(),
        payload_schema: PAYLOAD_SCHEMA.to_owned(),
        payload_digest: PAYLOAD_DIGEST.to_owned(),
    }
}

fn make_import_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_owner_epoch: u64,
    new_owner_epoch: u64,
) -> ImportReceipt {
    ImportReceipt {
        destination_jurisdiction: None,
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        prior_owner_epoch,
        new_owner_epoch,
        program_module_hash: MODULE_HASH.to_owned(),
        payload_schema: PAYLOAD_SCHEMA.to_owned(),
        payload_digest: PAYLOAD_DIGEST.to_owned(),
    }
}

proptest! {
    #[test]
    fn disabled_gate_refuses_begin_handoff_without_mutating_state(
        region_map_epoch in 1u64..=1000,
        owner_epoch in 1u64..=1000,
        requested_at in 0u64..=10_000_000,
        now_ms in 0u64..=10_000_000,
        entity_ref in arb_ident("entity"),
        handoff_id in arb_ident("hoff"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());

        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());

        let before_coord = ops.coordinator().clone();
        let before_snap = ops.ops_snapshot(now_ms);

        let err = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            "region-b",
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            requested_at,
        );
        prop_assert_eq!(err, Err(OpsError::HandoffsDisabled));
        prop_assert_eq!(ops.coordinator(), &before_coord);
        prop_assert_eq!(&ops.ops_snapshot(now_ms), &before_snap);
        prop_assert!(!before_snap.handoffs_enabled);
        prop_assert_eq!(before_snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(before_snap.in_transit_count, 0);
        prop_assert_eq!(before_snap.stuck_count, 0);
        prop_assert!(before_snap.entries.is_empty());
    }

    #[test]
    fn route_operation_serves_matching_route_and_rejects_stale_or_unknown(
        region_map_epoch in 1u64..=1000,
        owner_epoch in 1u64..=1000,
        stale_delta in 1u64..=500,
        now_ms in 0u64..=10_000_000,
        kind in arb_op_kind(),
        entity_ref in arb_ident("entity"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());
        let ops = HandoffOperations::new(coord);

        // Unknown entity fails closed with CoordinatorError::UnknownEntity.
        let unknown_ref = format!("{entity_ref}-missing");
        let unknown_res = ops.route_operation(&unknown_ref, None, kind, now_ms);
        prop_assert_eq!(
            unknown_res,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(unknown_ref)))
        );

        // No presented route serves at the current owner.
        let serve_none = ops.route_operation(&entity_ref, None, kind, now_ms);
        prop_assert_eq!(
            serve_none,
            Ok(RouteDecision::Serve {
                region: "region-a".to_owned(),
                owner_epoch,
            })
        );

        // Matching presented route serves at the current owner.
        let exact = ClientRoute {
            region: "region-a".to_owned(),
            owner_epoch,
        };
        prop_assert_eq!(
            ops.route_operation(&entity_ref, Some(&exact), kind, now_ms),
            Ok(RouteDecision::Serve {
                region: "region-a".to_owned(),
                owner_epoch,
            })
        );

        // Mismatched epoch returns StaleRoute with the current owner epoch.
        let stale_epoch_route = ClientRoute {
            region: "region-a".to_owned(),
            owner_epoch: owner_epoch.saturating_add(stale_delta),
        };
        match ops.route_operation(&entity_ref, Some(&stale_epoch_route), kind, now_ms) {
            Ok(RouteDecision::StaleRoute(stale)) => {
                prop_assert_eq!(&stale.entity_ref, &entity_ref);
                prop_assert_eq!(stale.presented_region, "region-a");
                prop_assert_eq!(stale.presented_owner_epoch, stale_epoch_route.owner_epoch);
                prop_assert_eq!(stale.current_region, "region-a");
                prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                prop_assert_eq!(stale.region_map_epoch, region_map_epoch);
                prop_assert!(stale.retryable);
            }
            other => prop_assert!(false, "expected StaleRoute for mismatched epoch, got {:?}", other),
        }

        // Mismatched region returns StaleRoute with the current owner region.
        let stale_region_route = ClientRoute {
            region: "region-b".to_owned(),
            owner_epoch,
        };
        match ops.route_operation(&entity_ref, Some(&stale_region_route), kind, now_ms) {
            Ok(RouteDecision::StaleRoute(stale)) => {
                prop_assert_eq!(stale.presented_region, "region-b");
                prop_assert_eq!(stale.current_region, "region-a");
                prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                prop_assert_eq!(stale.region_map_epoch, region_map_epoch);
                prop_assert!(stale.retryable);
            }
            other => prop_assert!(false, "expected StaleRoute for mismatched region, got {:?}", other),
        }
    }

    #[test]
    fn in_transit_fails_closed_for_both_reads_and_writes_and_reports_stuck_observability(
        region_map_epoch in 1u64..=500,
        owner_epoch in 1u64..=500,
        requested_at in 0u64..=1_000_000,
        export_delay in 0u64..=10_000,
        import_delay in 0u64..=10_000,
        entity_ref in arb_ident("entity"),
        handoff_id in arb_ident("hoff"),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, "region-a", owner_epoch).is_ok());

        let mut ops = HandoffOperations::with_gate(coord, true);
        prop_assert!(ops.handoffs_enabled());
        prop_assert!(ops
            .begin_handoff(
                &handoff_id,
                &entity_ref,
                "region-b",
                MODULE_HASH,
                PAYLOAD_SCHEMA,
                requested_at,
            )
            .is_ok());

        // Started stage: still served at source, not in transit, not stuck.
        let started_snap = ops.ops_snapshot(requested_at);
        prop_assert_eq!(started_snap.in_transit_count, 0);
        prop_assert_eq!(started_snap.stuck_count, 0);
        prop_assert_eq!(started_snap.entries.len(), 1);
        if let Some(entry) = started_snap.entries.first() {
            prop_assert_eq!(entry.stage, HandoffStage::Started);
            prop_assert_eq!(entry.reason, "awaiting_source_export");
            prop_assert!(!entry.stuck);
            prop_assert_eq!(entry.age_ms, 0);
            prop_assert_eq!(entry.since_last_progress_ms, 0);
        }

        // Dispatch export permit, then disable gate: in-flight handoff still progresses.
        prop_assert!(ops.mark_export_dispatched(&handoff_id).is_ok());
        ops.set_enabled(false);
        prop_assert!(!ops.handoffs_enabled());

        let export_at = requested_at.saturating_add(export_delay);
        let export_rcpt = make_export_receipt(
            &handoff_id,
            &entity_ref,
            "region-a",
            "region-b",
            owner_epoch,
        );
        prop_assert!(ops.coordinator_mut().observe_export(&export_rcpt, export_at).is_ok());

        // Past export fence: both Read and Write fail closed with InTransit.
        prop_assert!(ops.in_transit_status(&entity_ref, export_at).is_some());
        let src_route = ClientRoute {
            region: "region-a".to_owned(),
            owner_epoch,
        };
        for kind in [OperationKind::Read, OperationKind::Write] {
            let dec = ops.route_operation(&entity_ref, Some(&src_route), kind, export_at);
            prop_assert!(matches!(dec, Ok(RouteDecision::InTransit(_))));
        }

        // Immediately after export: in_transit_count == 1, not stuck.
        let exp_snap = ops.ops_snapshot(export_at);
        prop_assert!(!exp_snap.handoffs_enabled);
        prop_assert_eq!(exp_snap.in_transit_count, 1);
        prop_assert_eq!(exp_snap.stuck_count, 0);
        if let Some(entry) = exp_snap.entries.first() {
            prop_assert_eq!(entry.stage, HandoffStage::ExportObserved);
            prop_assert_eq!(entry.reason, "awaiting_destination_import");
            prop_assert!(!entry.stuck);
            prop_assert_eq!(entry.age_ms, export_delay);
            prop_assert_eq!(entry.since_last_progress_ms, 0);
        }

        // Strictly past STUCK_THRESHOLD_MS: classified stuck without mutating coordinator.
        let stuck_now = export_at
            .saturating_add(STUCK_THRESHOLD_MS)
            .saturating_add(1);
        let before_stuck_snap = ops.coordinator().clone();
        let stuck_snap = ops.ops_snapshot(stuck_now);
        prop_assert_eq!(ops.coordinator(), &before_stuck_snap);
        prop_assert_eq!(stuck_snap.in_transit_count, 1);
        prop_assert_eq!(stuck_snap.stuck_count, 1);
        if let Some(entry) = stuck_snap.entries.first() {
            prop_assert!(entry.stuck);
            prop_assert_eq!(entry.reason, "stuck_no_progress_over_threshold");
        }

        // Observe destination import and complete handoff.
        let new_epoch = owner_epoch.saturating_add(1);
        let import_at = export_at.saturating_add(import_delay);
        let import_rcpt = make_import_receipt(
            &handoff_id,
            &entity_ref,
            "region-a",
            "region-b",
            owner_epoch,
            new_epoch,
        );
        prop_assert!(ops.coordinator_mut().observe_import(&import_rcpt, import_at).is_ok());

        let imp_snap = ops.ops_snapshot(import_at);
        prop_assert_eq!(imp_snap.in_transit_count, 1);
        prop_assert_eq!(imp_snap.stuck_count, 0);
        if let Some(entry) = imp_snap.entries.first() {
            prop_assert_eq!(entry.stage, HandoffStage::ImportObserved);
            prop_assert_eq!(entry.reason, "awaiting_coordinator_completion");
            prop_assert!(!entry.stuck);
        }

        prop_assert!(ops.coordinator_mut().complete(&handoff_id).is_ok());
        prop_assert!(ops.in_transit_status(&entity_ref, import_at).is_none());
        let done_snap = ops.ops_snapshot(import_at);
        prop_assert_eq!(done_snap.in_transit_count, 0);
        prop_assert_eq!(done_snap.stuck_count, 0);
        prop_assert!(done_snap.entries.is_empty());

        // Old source route is now StaleRoute carrying destination and new_epoch.
        match ops.route_operation(&entity_ref, Some(&src_route), OperationKind::Write, import_at) {
            Ok(RouteDecision::StaleRoute(stale)) => {
                prop_assert_eq!(stale.current_region, "region-b");
                prop_assert_eq!(stale.new_owner_epoch, new_epoch);
                prop_assert!(stale.retryable);
            }
            other => prop_assert!(false, "expected StaleRoute after completion, got {:?}", other),
        }

        // New destination route serves cleanly.
        let dst_route = ClientRoute {
            region: "region-b".to_owned(),
            owner_epoch: new_epoch,
        };
        prop_assert_eq!(
            ops.route_operation(&entity_ref, Some(&dst_route), OperationKind::Read, import_at),
            Ok(RouteDecision::Serve {
                region: "region-b".to_owned(),
                owner_epoch: new_epoch,
            })
        );
    }
}
