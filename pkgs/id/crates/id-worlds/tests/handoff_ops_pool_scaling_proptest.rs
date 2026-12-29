//! Property-based tests for `world::handoff_operations` and `instance_pool::scaling`.
//!
//! Producer Wave 54 (`20261226-045603`, `Refs #20785`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::instance_pool::scaling::{
    InstancePoolOrchestrator, ParticipantRole, PoolError, RouteTarget, ScaleDecision,
    SpillCursorProof,
};
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, LanGameRegistration,
};
use id_worlds::world::{
    ClientRoute, Coordinator, CoordinatorError, ExportReceipt, HandoffOperations, HandoffStage,
    OperationKind, OpsError, RouteDecision, STUCK_THRESHOLD_MS,
};
use proptest::prelude::*;

const MODULE_HASH: &str = "mod-hash-wave54";
const PAYLOAD_SCHEMA: &str = "entity-payload/v1";
const PAYLOAD_DIGEST: &str = "digest-wave54";

fn make_reg(app_id: &str, max_players: u32, supports_spectators: bool) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("App {app_id}"),
        max_players,
        supports_spectators,
        default_persistence: InstancePersistenceClass::Ephemeral,
        requires_cross_world_write: false,
    }
}

fn export_receipt(
    handoff_id: &str,
    entity_ref: &str,
    source_region: &str,
    target_region: &str,
    prior_epoch: u64,
) -> ExportReceipt {
    ExportReceipt {
        destination_jurisdiction: None,
        handoff_id: handoff_id.to_owned(),
        entity_ref: entity_ref.to_owned(),
        source_region: source_region.to_owned(),
        target_region: target_region.to_owned(),
        prior_owner_epoch: prior_epoch,
        program_module_hash: MODULE_HASH.to_owned(),
        payload_schema: PAYLOAD_SCHEMA.to_owned(),
        payload_digest: PAYLOAD_DIGEST.to_owned(),
    }
}

proptest! {
    #[test]
    fn handoff_ops_disabled_gate_refuses_and_preserves_state(
        map_epoch in 1u64..1000,
        owner_epoch in 1u64..1000,
        requested_at in 0u64..1_000_000,
    ) {
        let mut coord = Coordinator::new(map_epoch);
        coord.register_owner("entity-a", "region-a", owner_epoch).unwrap();
        let mut ops = HandoffOperations::new(coord);
        prop_assert!(!ops.handoffs_enabled());
        let before = ops.coordinator().clone();

        let err = ops.begin_handoff(
            "h-disabled",
            "entity-a",
            "region-b",
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            requested_at,
        );
        prop_assert_eq!(err, Err(OpsError::HandoffsDisabled));
        prop_assert_eq!(ops.coordinator(), &before);
    }

    #[test]
    fn handoff_ops_route_operation_serve_and_stale_route(
        map_epoch in 1u64..500,
        owner_epoch in 1u64..500,
        presented_epoch in 0u64..500,
        same_region in any::<bool>(),
        is_write in any::<bool>(),
        now_ms in 0u64..10_000_000,
    ) {
        let mut coord = Coordinator::new(map_epoch);
        coord.register_owner("entity-1", "region-a", owner_epoch).unwrap();
        let ops = HandoffOperations::new(coord);
        let kind = if is_write { OperationKind::Write } else { OperationKind::Read };

        // No presented route always serves current owner.
        let unhinted = ops.route_operation("entity-1", None, kind, now_ms).unwrap();
        prop_assert_eq!(
            unhinted,
            RouteDecision::Serve {
                region: "region-a".to_owned(),
                owner_epoch,
            }
        );

        // Unknown entity fails closed with CoordinatorError::UnknownEntity.
        let unknown = ops.route_operation("entity-missing", None, kind, now_ms);
        prop_assert_eq!(
            unknown,
            Err(OpsError::Coordinator(CoordinatorError::UnknownEntity(
                "entity-missing".to_owned()
            )))
        );

        let route = ClientRoute {
            region: if same_region { "region-a".to_owned() } else { "region-b".to_owned() },
            owner_epoch: presented_epoch,
        };
        let decision = ops.route_operation("entity-1", Some(&route), kind, now_ms).unwrap();
        if same_region && presented_epoch == owner_epoch {
            prop_assert_eq!(
                decision,
                RouteDecision::Serve {
                    region: "region-a".to_owned(),
                    owner_epoch,
                }
            );
        } else {
            match decision {
                RouteDecision::StaleRoute(stale) => {
                    prop_assert_eq!(stale.entity_ref, "entity-1");
                    prop_assert_eq!(stale.presented_region, route.region);
                    prop_assert_eq!(stale.presented_owner_epoch, presented_epoch);
                    prop_assert_eq!(stale.current_region, "region-a");
                    prop_assert_eq!(stale.new_owner_epoch, owner_epoch);
                    prop_assert_eq!(stale.region_map_epoch, map_epoch);
                    prop_assert!(stale.retryable);
                }
                other => prop_assert!(false, "expected StaleRoute, got {other:?}"),
            }
        }
    }

    #[test]
    fn handoff_ops_in_transit_fails_closed_for_reads_and_writes_even_when_gate_disabled(
        owner_epoch in 1u64..1000,
        requested_at in 0u64..100_000,
        export_delta in 0u64..50_000,
        query_delta in 0u64..200_000,
        is_write in any::<bool>(),
    ) {
        let mut coord = Coordinator::new(7);
        coord.register_owner("entity-x", "region-a", owner_epoch).unwrap();
        let mut ops = HandoffOperations::with_gate(coord, true);
        ops.begin_handoff(
            "h-transit",
            "entity-x",
            "region-b",
            MODULE_HASH,
            PAYLOAD_SCHEMA,
            requested_at,
        )
        .unwrap();

        let export_at = requested_at.saturating_add(export_delta);
        let snap_started = ops.ops_snapshot(export_at);
        prop_assert_eq!(snap_started.in_transit_count, 0);
        prop_assert_eq!(snap_started.stuck_count, 0);
        prop_assert_eq!(snap_started.entries.len(), 1);
        prop_assert_eq!(snap_started.entries[0].stage, HandoffStage::Started);
        prop_assert_eq!(snap_started.entries[0].age_ms, export_at.saturating_sub(requested_at));

        let receipt = export_receipt("h-transit", "entity-x", "region-a", "region-b", owner_epoch);
        ops.coordinator_mut().observe_export(&receipt, export_at).unwrap();

        // Turning the gate off never strands an in-flight handoff.
        ops.set_enabled(false);
        let now_ms = export_at.saturating_add(query_delta);
        let kind = if is_write { OperationKind::Write } else { OperationKind::Read };
        let decision = ops.route_operation("entity-x", None, kind, now_ms).unwrap();
        prop_assert!(matches!(decision, RouteDecision::InTransit(_)));
        prop_assert!(ops.in_transit_status("entity-x", now_ms).is_some());

        let snap = ops.ops_snapshot(now_ms);
        prop_assert!(!snap.handoffs_enabled);
        prop_assert_eq!(snap.in_transit_count, 1);
        prop_assert_eq!(snap.entries.len(), 1);
        prop_assert_eq!(snap.entries[0].stage, HandoffStage::ExportObserved);
        prop_assert_eq!(snap.entries[0].since_last_progress_ms, query_delta);
        if query_delta > STUCK_THRESHOLD_MS {
            prop_assert!(snap.entries[0].stuck);
            prop_assert_eq!(snap.stuck_count, 1);
            prop_assert_eq!(snap.entries[0].reason, "stuck_no_progress_over_threshold");
        } else if query_delta < STUCK_THRESHOLD_MS {
            prop_assert!(!snap.entries[0].stuck);
            prop_assert_eq!(snap.stuck_count, 0);
            prop_assert_eq!(snap.entries[0].reason, "awaiting_destination_import");
        }
    }

    #[test]
    fn scaling_spill_cursor_proof_serde_roundtrip_and_deny_unknown(
        holder in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        replayed_position in any::<u64>(),
        proof in proptest::collection::vec(any::<u8>(), 0..=64),
    ) {
        let item = SpillCursorProof {
            holder,
            epoch,
            replayed_position,
            proof,
        };
        let encoded = serde_json::to_string(&item).unwrap();
        let decoded: SpillCursorProof = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, item);

        let mut obj: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        obj.as_object_mut()
            .unwrap()
            .insert("unexpected_extra".to_owned(), serde_json::json!(true));
        let bad_json = serde_json::to_string(&obj).unwrap();
        prop_assert!(serde_json::from_str::<SpillCursorProof>(&bad_json).is_err());
    }

    #[test]
    fn scaling_next_instance_seq_monotonic_and_clamped(
        updates in proptest::collection::vec(0u64..10_000, 1..25),
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        prop_assert_eq!(orch.next_instance_seq(), 1);
        let mut expected = 1u64;
        for seq in updates {
            orch.set_next_instance_seq(seq);
            expected = expected.max(seq.max(1));
            prop_assert_eq!(orch.next_instance_seq(), expected);
        }
    }

    #[test]
    fn scaling_spawn_cap_and_pinned_permanent_drain_protection(
        cap in 1usize..=5,
        spawn_at in 0u64..50_000,
        idle_after in 1_000u64..60_000,
        drain_delta in 0u64..120_000,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: cap,
            idle_drain_after_ms: idle_after,
            ..InstancePoolConfig::default()
        };
        let mut orch = InstancePoolOrchestrator::new("node-1", cfg);
        orch.register_game(make_reg("chess", 4, true));

        // Unregistered app fails closed.
        prop_assert_eq!(
            orch.spawn_local_instance("missing", None, HostingShape::CommunityHub, None, spawn_at),
            Err(PoolError::UnregisteredApp("missing".to_owned()))
        );

        let mut pinned_ids = Vec::new();
        let mut autosaved_ids = Vec::new();
        for idx in 0..cap {
            let persistence = match idx % 3 {
                0 => InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id: format!("pin-{idx}"),
                    lease_id: None,
                },
                1 => InstancePersistenceClass::AutoSaved {
                    checkpoint_interval_secs: 30,
                },
                _ => InstancePersistenceClass::Ephemeral,
            };
            let desc = orch
                .spawn_local_instance(
                    "chess",
                    None,
                    HostingShape::CommunityHub,
                    Some(persistence),
                    spawn_at,
                )
                .unwrap();
            match idx % 3 {
                0 => pinned_ids.push(desc.instance_id),
                1 => autosaved_ids.push(desc.instance_id),
                _ => {}
            }
        }

        // Reaching cap refuses additional local spawns.
        prop_assert_eq!(
            orch.spawn_local_instance("chess", None, HostingShape::CommunityHub, None, spawn_at),
            Err(PoolError::PoolSaturated {
                app_id: "chess".to_owned(),
            })
        );

        // Explicit drain_instance on PinnedPermanent fails closed.
        for pid in &pinned_ids {
            prop_assert_eq!(
                orch.drain_instance(pid),
                Err(PoolError::PinnedPermanentProtected(pid.clone()))
            );
        }

        let now_ms = spawn_at.saturating_add(drain_delta);
        let decisions = orch.evaluate_scaling("chess", 0, 1_000, now_ms);
        for d in &decisions {
            if let ScaleDecision::DrainIdle { instance_id, .. } = d {
                prop_assert!(!pinned_ids.contains(instance_id));
            }
        }

        let drained = orch.drain_idle(now_ms);
        for pid in &pinned_ids {
            prop_assert!(orch.instance(pid).is_some());
            prop_assert!(!drained.iter().any(|(id, _)| id == pid));
        }
        for (id, hook) in &drained {
            if autosaved_ids.contains(id) {
                prop_assert!(hook.is_some());
            } else {
                prop_assert!(hook.is_none());
            }
        }
    }

    #[test]
    fn scaling_route_participant_spectator_gate_and_restore_duplicate_guard(
        max_players in 1u32..=4,
        now_ms in 1u64..100_000,
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-1", InstancePoolConfig::default());
        orch.register_game(make_reg("duel", max_players, false));

        let spec_err = orch.route_participant("duel", ParticipantRole::Spectator, 0, 100, now_ms);
        prop_assert_eq!(
            spec_err,
            Err(PoolError::SpectatorsNotSupported("duel".to_owned()))
        );

        let first = orch
            .route_participant("duel", ParticipantRole::Player, 0, 100, now_ms)
            .unwrap();
        let spawned_id = match first {
            RouteTarget::SpawnedLocalInstance { instance_id, .. } => instance_id,
            other => {
                prop_assert!(false, "expected SpawnedLocalInstance, got {other:?}");
                unreachable!()
            }
        };

        let existing = orch.instance(&spawned_id).unwrap().clone();
        prop_assert_eq!(
            orch.restore_instance(existing),
            Err(PoolError::DuplicateInstanceId(spawned_id))
        );
    }
}
