#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    ClientRoute, Coordinator, ExportReceipt, HandoffOperations, OperationKind, OpsError,
    RouteDecision,
};

#[test]
fn handoff_operations_gates_begin_and_routes_client_requests() {
    let mut ops = HandoffOperations::with_gate(Coordinator::new(1), false);
    assert!(!ops.handoffs_enabled());
    ops.coordinator_mut()
        .register_owner("ent-op", "r1", 1)
        .unwrap();

    assert!(matches!(
        ops.begin_handoff("hf-op", "ent-op", "r2", "m1", "s1", 100),
        Err(OpsError::HandoffsDisabled)
    ));

    let fresh = ClientRoute {
        region: "r1".to_owned(),
        owner_epoch: 1,
    };
    assert!(matches!(
        ops.route_operation("ent-op", Some(&fresh), OperationKind::Write, 100)
            .unwrap(),
        RouteDecision::Serve { .. }
    ));

    let stale = ClientRoute {
        region: "r0".to_owned(),
        owner_epoch: 0,
    };
    assert!(matches!(
        ops.route_operation("ent-op", Some(&stale), OperationKind::Read, 100)
            .unwrap(),
        RouteDecision::StaleRoute { .. }
    ));

    ops.set_enabled(true);
    ops.begin_handoff("hf-op", "ent-op", "r2", "m1", "s1", 200)
        .unwrap();
    // Routing stays at the source until the export is observed.
    let exp = ExportReceipt {
        handoff_id: "hf-op".to_owned(),
        entity_ref: "ent-op".to_owned(),
        source_region: "r1".to_owned(),
        target_region: "r2".to_owned(),
        destination_jurisdiction: None,
        prior_owner_epoch: 1,
        program_module_hash: "m1".to_owned(),
        payload_schema: "s1".to_owned(),
        payload_digest: "d1".to_owned(),
    };
    ops.coordinator_mut()
        .reconcile("hf-op", Some(&exp), None, 200)
        .unwrap();
    assert!(matches!(
        ops.route_operation("ent-op", Some(&fresh), OperationKind::Write, 250)
            .unwrap(),
        RouteDecision::InTransit(_)
    ));
    let snap = ops.ops_snapshot(250);
    assert_eq!(snap.in_transit_count, 1);
}
