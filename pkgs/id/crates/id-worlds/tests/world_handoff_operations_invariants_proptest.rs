//! Property-based invariants for `id_worlds::world::handoff_operations` (Refs #20785).

use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, HandoffOperations, OperationKind, OpsError,
    RouteDecision,
};
use proptest::prelude::*;

fn region_strat() -> impl Strategy<Value = String> {
    (
        prop::collection::vec('a'..='z', 2),
        prop::collection::vec('a'..='z', 3),
        1u8..=9,
    )
        .prop_map(|(region, zone, suffix)| {
            format!(
                "{}-{}-{suffix}",
                region.into_iter().collect::<String>(),
                zone.into_iter().collect::<String>()
            )
        })
}

fn entity_strat() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof!['a'..='z', '0'..='9'], 1..=8)
        .prop_map(|suffix| format!("ent-{}", suffix.into_iter().collect::<String>()))
}

fn handoff_id_strat() -> impl Strategy<Value = String> {
    prop::collection::vec(prop_oneof!['0'..='9', 'a'..='f'], 8)
        .prop_map(|digits| digits.into_iter().collect())
}

proptest! {
    #[test]
    fn disabled_gate_refuses_new_handoffs_and_leaves_journal_empty(
        region_map_epoch in any::<u64>(),
        owner_epoch in any::<u64>(),
        entity_ref in entity_strat(),
        region in region_strat(),
        target_region in region_strat(),
        handoff_id in handoff_id_strat(),
        requested_at in any::<u64>(),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, &region, owner_epoch).is_ok());
        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());
        let err = ops.begin_handoff(
            &handoff_id,
            &entity_ref,
            &target_region,
            "sha256:00",
            "schema:v1",
            requested_at,
        );
        prop_assert_eq!(err, Err(OpsError::HandoffsDisabled));
        prop_assert!(ops.coordinator().journal().is_empty());
        prop_assert_eq!(ops.ops_snapshot(requested_at).entries.len(), 0);
    }

    #[test]
    fn matching_route_serves_and_mismatched_route_returns_stale_route(
        region_map_epoch in any::<u64>(),
        owner_epoch in any::<u64>(),
        delta in 1_u64..100,
        entity_ref in entity_strat(),
        region in region_strat(),
        other_region in region_strat(),
        now_ms in any::<u64>(),
        is_write in any::<bool>(),
    ) {
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, &region, owner_epoch).is_ok());
        let ops = HandoffOperations::new(coord);
        let kind = if is_write { OperationKind::Write } else { OperationKind::Read };

        // Exact match serves.
        let matching = ClientRoute {
            region: region.clone(),
            owner_epoch,
        };
        let decision = ops.route_operation(&entity_ref, Some(&matching), kind, now_ms);
        prop_assert_eq!(
            decision,
            Ok(RouteDecision::Serve {
                region: region.clone(),
                owner_epoch,
            })
        );

        // No presented route also serves.
        let none_decision = ops.route_operation(&entity_ref, None, kind, now_ms);
        prop_assert_eq!(
            none_decision,
            Ok(RouteDecision::Serve {
                region: region.clone(),
                owner_epoch,
            })
        );

        // Mismatched epoch returns retryable StaleRoute with new_owner_epoch.
        let bad_epoch = owner_epoch.wrapping_add(delta);
        let stale = ClientRoute {
            region: other_region.clone(),
            owner_epoch: bad_epoch,
        };
        match ops.route_operation(&entity_ref, Some(&stale), kind, now_ms) {
            Ok(RouteDecision::StaleRoute(info)) => {
                prop_assert!(info.retryable);
                prop_assert_eq!(info.entity_ref, entity_ref);
                prop_assert_eq!(info.presented_region, other_region);
                prop_assert_eq!(info.presented_owner_epoch, bad_epoch);
                prop_assert_eq!(info.current_region, region);
                prop_assert_eq!(info.new_owner_epoch, owner_epoch);
                prop_assert_eq!(info.region_map_epoch, region_map_epoch);
            }
            other => prop_assert!(false, "expected StaleRoute, got {other:?}"),
        }
    }

    #[test]
    fn unknown_entity_errors_instead_of_guessing(
        region_map_epoch in any::<u64>(),
        entity_ref in entity_strat(),
        now_ms in any::<u64>(),
        is_write in any::<bool>(),
    ) {
        let ops = HandoffOperations::new(Coordinator::new(region_map_epoch));
        let kind = if is_write { OperationKind::Write } else { OperationKind::Read };
        let res = ops.route_operation(&entity_ref, None, kind, now_ms);
        prop_assert_eq!(
            res,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(entity_ref)))
        );
    }

    #[test]
    fn started_handoff_snapshot_counts_and_saturating_ages(
        region_map_epoch in any::<u64>(),
        owner_epoch in any::<u64>(),
        entity_ref in entity_strat(),
        source in region_strat(),
        target in region_strat(),
        handoff_id in handoff_id_strat(),
        requested_at in any::<u64>(),
        now_ms in any::<u64>(),
    ) {
        prop_assume!(source != target);
        let mut coord = Coordinator::new(region_map_epoch);
        prop_assert!(coord.register_owner(&entity_ref, &source, owner_epoch).is_ok());
        let mut ops = HandoffOperations::with_gate(coord, true);
        prop_assert!(
            ops.begin_handoff(
                &handoff_id,
                &entity_ref,
                &target,
                "sha256:01",
                "schema:v1",
                requested_at,
            )
            .is_ok()
        );
        // Flipping gate off must not hide the already-started handoff from snapshots.
        ops.set_enabled(false);
        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(!snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
        prop_assert_eq!(snap.in_transit_count, 0);
        prop_assert_eq!(snap.entries.len(), 1);
        let entry = &snap.entries[0];
        prop_assert_eq!(entry.age_ms, now_ms.saturating_sub(requested_at));
        prop_assert_eq!(entry.since_last_progress_ms, now_ms.saturating_sub(requested_at));
        prop_assert_eq!(entry.reason, "awaiting_source_export");
    }
}
