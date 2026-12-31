//! Property-based edge-case tests for [`id_worlds::instance_pool::scaling`].

use id_worlds::instance_pool::scaling::{
    InstancePoolOrchestrator, ParticipantRole, PoolError, RouteTarget,
};
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, LanGameRegistration,
};
use proptest::prelude::*;

fn slug_strategy() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[a-z][a-z0-9_-]{1,14}")
        .map(|s| s.boxed())
        .unwrap_or_else(|_| Just("arcade".to_owned()).boxed())
}

fn registration(
    app_id: &str,
    max_players: u32,
    supports_spectators: bool,
    default_persistence: InstancePersistenceClass,
) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("App {app_id}"),
        max_players,
        supports_spectators,
        default_persistence,
        requires_cross_world_write: false,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn unregistered_app_fails_closed_on_spawn_and_route(
        app_id in slug_strategy(),
        now_ms in 0u64..100_000u64,
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let spawn_err =
            orch.spawn_local_instance(&app_id, None, HostingShape::SoloLan, None, now_ms);
        prop_assert_eq!(spawn_err, Err(PoolError::UnregisteredApp(app_id.clone())));

        let route_err = orch.route_participant(&app_id, ParticipantRole::Player, 0, 1_000, now_ms);
        prop_assert_eq!(route_err, Err(PoolError::UnregisteredApp(app_id)));
    }

    #[test]
    fn spectator_routing_refused_when_app_disables_spectators(
        app_id in slug_strategy(),
        max_players in 1u32..16u32,
        now_ms in 0u64..100_000u64,
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        orch.register_game(registration(
            &app_id,
            max_players,
            false,
            InstancePersistenceClass::Ephemeral,
        ));
        let res = orch.route_participant(&app_id, ParticipantRole::Spectator, 0, 1_000, now_ms);
        prop_assert_eq!(res, Err(PoolError::SpectatorsNotSupported(app_id)));
    }

    #[test]
    fn pinned_permanent_instance_is_protected_from_explicit_and_idle_drain(
        app_id in slug_strategy(),
        pin_id in slug_strategy(),
        idle_after_ms in 100u64..10_000u64,
    ) {
        let config = InstancePoolConfig {
            idle_drain_after_ms: idle_after_ms,
            ..InstancePoolConfig::default()
        };
        let mut orch = InstancePoolOrchestrator::new("node-local", config);
        orch.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: pin_id,
                lease_id: None,
            },
        ));
        let desc = orch
            .spawn_local_instance(&app_id, None, HostingShape::SoloLan, None, 1_000)
            .map_err(|err| TestCaseError::fail(format!("spawn failed: {err}")))?;

        let drained = orch.drain_idle(1_000u64.saturating_add(idle_after_ms).saturating_add(5_000));
        prop_assert!(drained.is_empty());
        prop_assert!(orch.instance(&desc.instance_id).is_some());

        let explicit = orch.drain_instance(&desc.instance_id);
        prop_assert_eq!(explicit, Err(PoolError::PinnedPermanentProtected(desc.instance_id)));
    }

    #[test]
    fn autosaved_idle_drain_emits_checkpoint_hook_matching_last_load(
        app_id in slug_strategy(),
        last_sequence in 1u64..50_000u64,
        head_byte in any::<u8>(),
        idle_after_ms in 100u64..5_000u64,
    ) {
        let config = InstancePoolConfig {
            idle_drain_after_ms: idle_after_ms,
            ..InstancePoolConfig::default()
        };
        let mut orch = InstancePoolOrchestrator::new("node-local", config);
        orch.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: 30,
            },
        ));
        let desc = orch
            .spawn_local_instance(&app_id, None, HostingShape::SoloLan, None, 1_000)
            .map_err(|err| TestCaseError::fail(format!("spawn failed: {err}")))?;

        let graph_head = [head_byte; 32];
        orch.update_instance_load(&desc.instance_id, 0, 0, last_sequence, graph_head, 1_000)
            .map_err(|err| TestCaseError::fail(format!("update_instance_load failed: {err}")))?;

        let victims = orch.drain_idle(1_000u64.saturating_add(idle_after_ms).saturating_add(1));
        prop_assert_eq!(victims.len(), 1);
        let (victim_id, hook_opt) = &victims[0];
        prop_assert_eq!(victim_id, &desc.instance_id);
        let Some(hook) = hook_opt else {
            return Err(TestCaseError::fail("expected DrainCheckpointHook for AutoSaved"));
        };
        prop_assert_eq!(&hook.instance_id, &desc.instance_id);
        prop_assert_eq!(&hook.world_name, &desc.world_id);
        prop_assert_eq!(hook.last_sequence, last_sequence);
        prop_assert_eq!(hook.graph_head, graph_head);
        prop_assert!(orch.instance(&desc.instance_id).is_none());
    }

    #[test]
    fn route_participant_spawns_on_empty_pool_then_reuses_local_capacity(
        app_id in slug_strategy(),
        max_players in 2u32..8u32,
        now_ms in 1_000u64..50_000u64,
    ) {
        let mut orch = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        orch.register_game(registration(
            &app_id,
            max_players,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let first = orch
            .route_participant(&app_id, ParticipantRole::Player, 0, 1_000, now_ms)
            .map_err(|err| TestCaseError::fail(format!("first route failed: {err}")))?;
        let spawned_id = match first {
            RouteTarget::SpawnedLocalInstance { instance_id, .. } => instance_id,
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected SpawnedLocalInstance, got {other:?}"
                )));
            }
        };

        let second = orch
            .route_participant(
                &app_id,
                ParticipantRole::Player,
                0,
                1_000,
                now_ms.saturating_add(10),
            )
            .map_err(|err| TestCaseError::fail(format!("second route failed: {err}")))?;
        match second {
            RouteTarget::LocalInstance { instance_id, .. } => {
                prop_assert_eq!(instance_id, spawned_id);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "expected LocalInstance reuse, got {other:?}"
                )));
            }
        }
    }
}
