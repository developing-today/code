#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::world::{
    ClientRoute, Coordinator, HandoffOperations, OperationKind, OpsError, RouteDecision,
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
        ops.route_operation("ent-op", Some(&fresh), OperationKind::Write, 100).unwrap(),
        RouteDecision::Serve { .. }
    ));

    let stale = ClientRoute {
        region: "r0".to_owned(),
        owner_epoch: 0,
    };
    assert!(matches!(
        ops.route_operation("ent-op", Some(&stale), OperationKind::Read, 100).unwrap(),
        RouteDecision::StaleRoute { .. }
    ));

    ops.set_enabled(true);
    ops.begin_handoff("hf-op", "ent-op", "r2", "m1", "s1", 200).unwrap();
    assert!(matches!(
        ops.route_operation("ent-op", Some(&fresh), OperationKind::Write, 250).unwrap(),
        RouteDecision::InTransit(_)
    ));
    let snap = ops.ops_snapshot(250);
    assert_eq!(snap.in_transit_count, 1);
}
