//! Property-based audit tests for `id_worlds::world::handoff_operations`
//! (Run 132456, Refs #20785).
//!
//! Exercises public, ungated APIs re-exported through `id_worlds::world`:
//! 1. Feature gate precedence (`OpsError::HandoffsDisabled`) and zero state
//!    mutation on refused `begin_handoff` / `begin_handoff_in_jurisdiction`.
//! 2. `route_operation` parity across `OperationKind::Read` and `Write` for
//!    exact routes (`Serve`), mismatched region/epoch (`StaleRoute` with
//!    `retryable == true`), and unknown entities (`UnknownEntity`).
//! 3. `ops_snapshot` entity ordering, `in_transit_count` / `stuck_count`
//!    consistency, reason string stability, and saturating age math when
//!    `now_ms < requested_at` or `now_ms == u64::MAX`.
//! 4. `with_gate` / `set_enabled` toggling without mutating coordinator state.
//! 5. `HandoffOperations::new_for_world` refusal on unassigned jurisdiction.

use std::path::Path;

use id_worlds::host::{HostFile, WorldRecord};
use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, HandoffOperations, HandoffStage, OperationKind,
    OpsError, RouteDecision, StaleRoute,
};
use proptest::prelude::*;

const MODULE: &str = "module-hash-audit-132456";
const SCHEMA: &str = "entity-payload/v1";

fn make_bound_ops(
    jurisdiction: &str,
    map_epoch: u64,
    initial_enabled: bool,
) -> Result<HandoffOperations, String> {
    let mut host = HostFile::empty(Path::new("/srv/id-worlds"));
    host.worlds
        .insert("arena".to_owned(), WorldRecord::default());
    host.bind_jurisdiction("arena", jurisdiction)
        .map_err(|e| format!("bind_jurisdiction: {e}"))?;
    let coord = Coordinator::new_for_world(&host.worlds["arena"], jurisdiction, map_epoch)
        .map_err(|e| format!("new_for_world: {e}"))?;
    Ok(HandoffOperations::with_gate(coord, initial_enabled))
}

fn boundary_u64() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

proptest! {
    #[test]
    fn disabled_gate_precedes_authority_and_preserves_state(
        entity_ref in "entity-[a-z0-9]{1,8}",
        region in "region-[a-z]{1,4}",
        target in "region-[a-z]{1,4}",
        owner_epoch in boundary_u64(),
        map_epoch in boundary_u64(),
        requested_at in boundary_u64(),
    ) {
        let Ok(mut ops) = make_bound_ops("us", map_epoch, false) else {
            return Err(TestCaseError::fail("failed to build bound ops"));
        };
        if ops
            .coordinator_mut()
            .register_owner_in_jurisdiction(&entity_ref, &region, owner_epoch, Some("us"))
            .is_err()
        {
            return Err(TestCaseError::fail("register_owner_in_jurisdiction failed"));
        }

        let journal_len_before = ops.coordinator().journal().len();
        let snap_before = ops.ops_snapshot(requested_at);
        prop_assert!(!ops.handoffs_enabled());
        prop_assert!(!snap_before.handoffs_enabled);

        prop_assert_eq!(
            ops.begin_handoff("h-1", &entity_ref, &target, MODULE, SCHEMA, requested_at),
            Err(OpsError::HandoffsDisabled)
        );
        for label in [None, Some("eu"), Some("us")] {
            prop_assert_eq!(
                ops.begin_handoff_in_jurisdiction(
                    "h-2",
                    &entity_ref,
                    &target,
                    label,
                    MODULE,
                    SCHEMA,
                    requested_at,
                ),
                Err(OpsError::HandoffsDisabled)
            );
        }

        prop_assert_eq!(ops.coordinator().journal().len(), journal_len_before);
        prop_assert_eq!(ops.ops_snapshot(requested_at), snap_before);
    }

    #[test]
    fn route_operation_serves_exact_and_flags_stale_for_read_and_write(
        entity_ref in "entity-[a-z0-9]{1,8}",
        region in "region-[a-z]{1,4}",
        owner_epoch in boundary_u64(),
        map_epoch in boundary_u64(),
        now_ms in boundary_u64(),
        enabled in any::<bool>(),
    ) {
        let Ok(mut ops) = make_bound_ops("us", map_epoch, enabled) else {
            return Err(TestCaseError::fail("failed to build bound ops"));
        };
        if ops
            .coordinator_mut()
            .register_owner_in_jurisdiction(&entity_ref, &region, owner_epoch, Some("us"))
            .is_err()
        {
            return Err(TestCaseError::fail("register_owner_in_jurisdiction failed"));
        }

        let exact = ClientRoute {
            region: region.clone(),
            owner_epoch,
        };
        let wrong_region = ClientRoute {
            region: format!("{region}-old"),
            owner_epoch,
        };
        let wrong_epoch = ClientRoute {
            region: region.clone(),
            owner_epoch: owner_epoch.wrapping_add(1),
        };

        for kind in [OperationKind::Read, OperationKind::Write] {
            prop_assert_eq!(
                ops.route_operation(&entity_ref, None, kind, now_ms),
                Ok(RouteDecision::Serve {
                    region: region.clone(),
                    owner_epoch,
                })
            );
            prop_assert_eq!(
                ops.route_operation(&entity_ref, Some(&exact), kind, now_ms),
                Ok(RouteDecision::Serve {
                    region: region.clone(),
                    owner_epoch,
                })
            );
            prop_assert_eq!(
                ops.route_operation(&entity_ref, Some(&wrong_region), kind, now_ms),
                Ok(RouteDecision::StaleRoute(StaleRoute {
                    entity_ref: entity_ref.clone(),
                    presented_region: wrong_region.region.clone(),
                    presented_owner_epoch: owner_epoch,
                    current_region: region.clone(),
                    new_owner_epoch: owner_epoch,
                    region_map_epoch: map_epoch,
                    retryable: true,
                }))
            );
            prop_assert_eq!(
                ops.route_operation(&entity_ref, Some(&wrong_epoch), kind, now_ms),
                Ok(RouteDecision::StaleRoute(StaleRoute {
                    entity_ref: entity_ref.clone(),
                    presented_region: region.clone(),
                    presented_owner_epoch: wrong_epoch.owner_epoch,
                    current_region: region.clone(),
                    new_owner_epoch: owner_epoch,
                    region_map_epoch: map_epoch,
                    retryable: true,
                }))
            );

            let unknown = "entity-missing-xyz";
            prop_assert_eq!(
                ops.route_operation(unknown, None, kind, now_ms),
                Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(
                    unknown.to_owned()
                )))
            );
        }
    }

    #[test]
    fn ops_snapshot_orders_entries_and_saturates_ages(
        count in 1_usize..=6_usize,
        requested_at in boundary_u64(),
        now_ms in boundary_u64(),
        map_epoch in boundary_u64(),
    ) {
        let Ok(mut ops) = make_bound_ops("us", map_epoch, true) else {
            return Err(TestCaseError::fail("failed to build bound ops"));
        };

        for idx in (0..count).rev() {
            let entity = format!("entity-{idx:02}");
            let handoff_id = format!("h-{idx:02}");
            if ops
                .coordinator_mut()
                .register_owner_in_jurisdiction(&entity, "region-a", 1, Some("us"))
                .is_err()
            {
                return Err(TestCaseError::fail("register_owner_in_jurisdiction failed"));
            }
            if ops
                .begin_handoff_in_jurisdiction(
                    &handoff_id,
                    &entity,
                    "region-b",
                    Some("us"),
                    MODULE,
                    SCHEMA,
                    requested_at,
                )
                .is_err()
            {
                return Err(TestCaseError::fail("begin_handoff_in_jurisdiction failed"));
            }
        }

        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(snap.handoffs_enabled);
        prop_assert_eq!(snap.region_map_epoch, map_epoch);
        prop_assert_eq!(snap.entries.len(), count);
        prop_assert_eq!(snap.in_transit_count, 0);
        prop_assert_eq!(
            snap.stuck_count,
            snap.entries.iter().filter(|e| e.stuck).count()
        );

        let mut prev_entity: Option<&str> = None;
        for entry in &snap.entries {
            if let Some(prev) = prev_entity {
                prop_assert!(prev < entry.entity_ref.as_str());
            }
            prev_entity = Some(entry.entity_ref.as_str());
            prop_assert_eq!(entry.stage, HandoffStage::Started);
            prop_assert_eq!(entry.age_ms, now_ms.saturating_sub(requested_at));
            prop_assert_eq!(
                entry.since_last_progress_ms,
                now_ms.saturating_sub(requested_at)
            );
            if !entry.stuck {
                prop_assert_eq!(entry.reason, "awaiting_source_export");
            }
        }

        ops.set_enabled(false);
        let snap_after = ops.ops_snapshot(now_ms);
        prop_assert!(!snap_after.handoffs_enabled);
        prop_assert_eq!(snap_after.region_map_epoch, snap.region_map_epoch);
        prop_assert_eq!(snap_after.in_transit_count, snap.in_transit_count);
        prop_assert_eq!(snap_after.stuck_count, snap.stuck_count);
        prop_assert_eq!(snap_after.entries, snap.entries);
    }
}

#[test]
fn new_for_world_rejects_unassigned_jurisdiction() {
    let record = WorldRecord::default();
    let res = HandoffOperations::new_for_world(&record, 1);
    assert_eq!(
        res.err(),
        Some(CoordinatorError::WorldJurisdictionUnassigned)
    );
}
