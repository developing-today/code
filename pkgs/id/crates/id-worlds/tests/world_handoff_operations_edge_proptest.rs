//! Property-based edge-case tests for `id_worlds::world::handoff_operations`
//! feature-gate precedence, jurisdiction enforcement, client routing, and snapshot invariants.

use std::path::Path;

use id_worlds::host::{HostFile, WorldRecord};
use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, HandoffOperations, HandoffStage, OperationKind,
    OpsError, RouteDecision,
};
use proptest::prelude::*;

fn build_bound_ops(
    world_name: &str,
    jurisdiction: &str,
    region_map_epoch: u64,
    entity_ref: &str,
    region: &str,
    owner_epoch: u64,
) -> Result<HandoffOperations, String> {
    let mut host = HostFile::empty(Path::new("/srv/id-worlds"));
    host.worlds
        .insert(world_name.to_owned(), WorldRecord::default());
    host.bind_jurisdiction(world_name, jurisdiction)
        .map_err(|e| format!("bind_jurisdiction: {e}"))?;
    let world = host
        .worlds
        .get(world_name)
        .ok_or_else(|| "missing world record".to_owned())?;
    let mut coord = Coordinator::new_for_world(world, jurisdiction, region_map_epoch)
        .map_err(|e| format!("new_for_world: {e}"))?;
    coord
        .register_owner_in_jurisdiction(entity_ref, region, owner_epoch, Some(jurisdiction))
        .map_err(|e| format!("register_owner: {e}"))?;
    Ok(HandoffOperations::new(coord))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn disabled_gate_always_refuses_without_mutating_coordinator(
        world_name in "[a-z][a-z0-9-]{1,12}",
        entity_ref in "entity-[a-z0-9]{1,10}",
        handoff_id in "h-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        requested_at in 0u64..1_000_000u64,
    ) {
        let built = build_bound_ops(
            &world_name,
            "us",
            region_map_epoch,
            &entity_ref,
            "region-a",
            owner_epoch,
        );
        prop_assert!(built.is_ok());
        if let Ok(mut ops) = built {
            prop_assert!(!ops.handoffs_enabled());
            let before = ops.coordinator().clone();

            for dest_jur in [None, Some("eu"), Some("us")] {
                let res = ops.begin_handoff_in_jurisdiction(
                    &handoff_id,
                    &entity_ref,
                    "region-b",
                    dest_jur,
                    "mod-hash-1",
                    "entity-payload/v1",
                    requested_at,
                );
                prop_assert_eq!(res, Err(OpsError::HandoffsDisabled));
                prop_assert_eq!(ops.coordinator(), &before);
            }

            let snap = ops.ops_snapshot(requested_at);
            prop_assert!(!snap.handoffs_enabled);
            prop_assert_eq!(snap.region_map_epoch, region_map_epoch);
            prop_assert_eq!(snap.in_transit_count, 0);
            prop_assert_eq!(snap.stuck_count, 0);
            prop_assert!(snap.entries.is_empty());
        }
    }

    #[test]
    fn route_operation_serves_matching_and_flags_stale_routes(
        world_name in "[a-z][a-z0-9-]{1,12}",
        entity_ref in "entity-[a-z0-9]{1,10}",
        unknown_ref in "unknown-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        now_ms in 0u64..1_000_000u64,
        is_write in any::<bool>(),
    ) {
        let built = build_bound_ops(
            &world_name,
            "us",
            region_map_epoch,
            &entity_ref,
            "region-a",
            owner_epoch,
        );
        prop_assert!(built.is_ok());
        if let Ok(ops) = built {
            let kind = if is_write {
                OperationKind::Write
            } else {
                OperationKind::Read
            };

            let serve_none = ops.route_operation(&entity_ref, None, kind, now_ms);
            prop_assert_eq!(
                serve_none,
                Ok(RouteDecision::Serve {
                    region: "region-a".to_owned(),
                    owner_epoch,
                })
            );

            let matching = ClientRoute {
                region: "region-a".to_owned(),
                owner_epoch,
            };
            let serve_match = ops.route_operation(&entity_ref, Some(&matching), kind, now_ms);
            prop_assert_eq!(
                serve_match,
                Ok(RouteDecision::Serve {
                    region: "region-a".to_owned(),
                    owner_epoch,
                })
            );

            let stale_epoch = ClientRoute {
                region: "region-a".to_owned(),
                owner_epoch: owner_epoch.wrapping_add(1),
            };
            let stale_res = ops.route_operation(&entity_ref, Some(&stale_epoch), kind, now_ms);
            prop_assert!(matches!(stale_res, Ok(RouteDecision::StaleRoute(_))));
            if let Ok(RouteDecision::StaleRoute(sr)) = stale_res {
                prop_assert_eq!(sr.entity_ref, entity_ref.clone());
                prop_assert_eq!(sr.current_region, "region-a");
                prop_assert_eq!(sr.new_owner_epoch, owner_epoch);
                prop_assert_eq!(sr.region_map_epoch, region_map_epoch);
                prop_assert!(sr.retryable);
            }

            let stale_region = ClientRoute {
                region: "region-b".to_owned(),
                owner_epoch,
            };
            let stale_reg_res =
                ops.route_operation(&entity_ref, Some(&stale_region), kind, now_ms);
            prop_assert!(matches!(stale_reg_res, Ok(RouteDecision::StaleRoute(_))));

            let unknown_res = ops.route_operation(&unknown_ref, None, kind, now_ms);
            prop_assert_eq!(
                unknown_res,
                Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(
                    unknown_ref
                )))
            );
        }
    }

    #[test]
    fn enabled_handoff_tracks_started_stage_and_saturating_age(
        world_name in "[a-z][a-z0-9-]{1,12}",
        entity_ref in "entity-[a-z0-9]{1,10}",
        handoff_id in "h-[a-z0-9]{1,10}",
        region_map_epoch in 1u64..1_000u64,
        owner_epoch in 1u64..1_000u64,
        requested_at in 100u64..100_000u64,
        elapsed in 0u64..5_000u64,
    ) {
        let built = build_bound_ops(
            &world_name,
            "us",
            region_map_epoch,
            &entity_ref,
            "region-a",
            owner_epoch,
        );
        prop_assert!(built.is_ok());
        if let Ok(mut ops) = built {
            ops.set_enabled(true);
            prop_assert!(ops.handoffs_enabled());

            // Missing destination jurisdiction is refused on bound coordinator
            let no_jur = ops.begin_handoff(
                &handoff_id,
                &entity_ref,
                "region-b",
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            );
            prop_assert_eq!(
                no_jur,
                Err(OpsError::Coordinator(
                    CoordinatorError::WorldJurisdictionUnassigned
                ))
            );

            // Matching jurisdiction starts handoff cleanly
            let ok = ops.begin_handoff_in_jurisdiction(
                &handoff_id,
                &entity_ref,
                "region-b",
                Some("us"),
                "mod-hash-1",
                "entity-payload/v1",
                requested_at,
            );
            prop_assert_eq!(ok, Ok(()));

            let now_ms = requested_at.saturating_add(elapsed);
            let snap = ops.ops_snapshot(now_ms);
            prop_assert!(snap.handoffs_enabled);
            prop_assert_eq!(snap.entries.len(), 1);
            prop_assert_eq!(snap.in_transit_count, 0);
            prop_assert_eq!(snap.stuck_count, 0);
            if let Some(entry) = snap.entries.first() {
                prop_assert_eq!(entry.entity_ref.as_str(), entity_ref.as_str());
                prop_assert_eq!(entry.handoff_id.as_str(), handoff_id.as_str());
                prop_assert_eq!(entry.stage, HandoffStage::Started);
                prop_assert_eq!(entry.age_ms, elapsed);
                prop_assert_eq!(entry.reason, "awaiting_source_export");
                prop_assert!(!entry.stuck);
            }

            // Clock skew (now_ms < requested_at) saturates age to 0 without underflow
            let skew_snap = ops.ops_snapshot(requested_at.saturating_sub(1));
            if let Some(entry) = skew_snap.entries.first() {
                prop_assert_eq!(entry.age_ms, 0);
                prop_assert_eq!(entry.since_last_progress_ms, 0);
            }
        }
    }
}
