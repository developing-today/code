//! Property-based tests for [`id_worlds::instance_pool::scaling`]
//! (audited in Wave 96, Refs #20785).

use ed25519_dalek::SigningKey;
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration, ParticipantRole, PoolError, RouteTarget, SpillCursorProof,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn slug_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{1,14}"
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
    #[test]
    fn player_routing_scales_up_to_exact_local_capacity_then_fails_closed(
        app_id in slug_strategy(),
        max_instances in 1_u8..=4_u8,
        max_players in 1_u8..=4_u8,
        base_ms in 1_000_u64..100_000_u64,
    ) {
        let max_inst_usize = usize::from(max_instances);
        let max_players_u32 = u32::from(max_players);
        let total_slots = max_inst_usize * usize::from(max_players);

        let cfg = InstancePoolConfig {
            max_local_instances_per_app: max_inst_usize,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(registration(
            &app_id,
            max_players_u32,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let mut spawned_count: usize = 0;
        for slot in 0..total_slots {
            let now_ms = base_ms.saturating_add(u64::try_from(slot).unwrap_or(0));
            let target = pool
                .route_participant(&app_id, ParticipantRole::Player, 10, 1_000, now_ms)
                .map_err(|err| TestCaseError::fail(format!("unexpected route failure at slot {slot}: {err}")))?;
            match target {
                RouteTarget::SpawnedLocalInstance { .. } => spawned_count += 1,
                RouteTarget::LocalInstance { .. } => {}
                other => {
                    return Err(TestCaseError::fail(format!(
                        "expected local placement without spill peers, got {other:?}"
                    )));
                }
            }
        }

        prop_assert_eq!(spawned_count, max_inst_usize);
        prop_assert_eq!(pool.instances_for_app(&app_id).len(), max_inst_usize);

        let overflow = pool.route_participant(
            &app_id,
            ParticipantRole::Player,
            10,
            1_000,
            base_ms.saturating_add(1_000),
        );
        prop_assert!(matches!(
            overflow,
            Err(PoolError::PoolSaturated { app_id: ref err_app }) if err_app == &app_id
        ), "assertion failed");
    }

    #[test]
    fn unregistered_app_and_disabled_spectators_fail_closed(
        app_id in slug_strategy(),
        missing_app in slug_strategy(),
        now_ms in 1_u64..100_000_u64,
    ) {
        prop_assume!(app_id != missing_app);
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        pool.register_game(registration(
            &app_id,
            4,
            false,
            InstancePersistenceClass::Ephemeral,
        ));

        let missing_res = pool.route_participant(&missing_app, ParticipantRole::Player, 1, 100, now_ms);
        prop_assert!(matches!(
            missing_res,
            Err(PoolError::UnregisteredApp(ref name)) if name == &missing_app
        ));

        let spec_res = pool.route_participant(&app_id, ParticipantRole::Spectator, 1, 100, now_ms);
        prop_assert!(matches!(
            spec_res,
            Err(PoolError::SpectatorsNotSupported(ref name)) if name == &app_id
        ));

        let missing_load = pool.update_instance_load("nonexistent-inst-1", 0, 0, 0, [0_u8; 32], now_ms);
        prop_assert!(matches!(
            missing_load,
            Err(PoolError::InstanceNotFound(_))
        ));
    }

    #[test]
    fn drain_idle_protects_pinned_permanent_and_emits_autosave_hook_only_for_autosaved(
        app_id in slug_strategy(),
        idle_after_ms in 1_000_u64..60_000_u64,
        start_ms in 1_000_u64..100_000_u64,
        interval_secs in 10_u64..600_u64,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: 8,
            idle_drain_after_ms: idle_after_ms,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let eph = pool
            .spawn_local_instance(
                &app_id,
                None,
                HostingShape::CommunityHub,
                Some(InstancePersistenceClass::Ephemeral),
                start_ms,
            )
            .map_err(|err| TestCaseError::fail(format!("spawn ephemeral failed: {err}")))?;
        let auto = pool
            .spawn_local_instance(
                &app_id,
                None,
                HostingShape::CommunityHub,
                Some(InstancePersistenceClass::AutoSaved {
                    checkpoint_interval_secs: interval_secs,
                }),
                start_ms,
            )
            .map_err(|err| TestCaseError::fail(format!("spawn autosaved failed: {err}")))?;
        let pinned = pool
            .spawn_local_instance(
                &app_id,
                None,
                HostingShape::HostedBackstop,
                Some(InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id: format!("pin-{app_id}"),
                    lease_id: None,
                }),
                start_ms,
            )
            .map_err(|err| TestCaseError::fail(format!("spawn pinned failed: {err}")))?;

        let drained = pool.drain_idle(start_ms.saturating_add(idle_after_ms).saturating_add(1));
        prop_assert_eq!(drained.len(), 2);

        let mut saw_eph = false;
        let mut saw_auto = false;
        for (id, hook) in drained {
            prop_assert_ne!(id.as_str(), pinned.instance_id.as_str());
            if id == eph.instance_id {
                prop_assert!(hook.is_none());
                saw_eph = true;
            } else if id == auto.instance_id {
                prop_assert!(hook.is_some());
                saw_auto = true;
            }
        }
        prop_assert!(saw_eph && saw_auto);
        prop_assert_eq!(pool.instances_for_app(&app_id).len(), 1);
        prop_assert_eq!(
            pool.instances_for_app(&app_id)[0].instance_id.as_str(),
            pinned.instance_id.as_str()
        );
    }

    #[test]
    fn forged_spill_cursor_proof_is_always_refused(
        peer_id in slug_strategy(),
        key_byte in 1_u8..=250_u8,
        epoch in 1_u64..1_000_u64,
        pos in 1_u64..100_000_u64,
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[key_byte; 32]);
        pool.configure_spill_peer(&peer_id, key.verifying_key());

        let forged = SpillCursorProof {
            holder: peer_id.clone(),
            epoch,
            replayed_position: pos,
            proof: vec![0_u8; 64],
        };
        let res = pool.register_peer_cursor_proof(forged);
        prop_assert!(matches!(
            res,
            Err(PoolError::InvalidSpillCursorProof(ref holder)) if holder == &peer_id
        ));
    }
}
