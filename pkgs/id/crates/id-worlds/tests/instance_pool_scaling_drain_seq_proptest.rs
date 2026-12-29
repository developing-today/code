//! Property-based tests for `instance_pool::scaling` monotonic sequence, cap, and drain invariants.

use id_worlds::instance_pool::scaling::{InstancePoolOrchestrator, PoolError};
use id_worlds::instance_pool::{
    GameInstanceDescriptor, HostingShape, InstancePersistenceClass, InstancePoolConfig,
    LanGameRegistration,
};
use proptest::prelude::*;

fn app_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9-]{2,14}"
}

fn test_registration(
    app_id: &str,
    max_players: u32,
    persistence: InstancePersistenceClass,
) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("App {app_id}"),
        max_players,
        supports_spectators: true,
        default_persistence: persistence,
        requires_cross_world_write: false,
    }
}

proptest! {
    #[test]
    fn next_instance_seq_is_monotonic_across_set_and_restore(
        app in app_slug(),
        seqs in prop::collection::vec(0_u64..100_000, 1..16),
        restore_suffix in 1_u64..50_000,
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let mut high_water = 1_u64;
        prop_assert_eq!(pool.next_instance_seq(), 1);

        for s in seqs {
            pool.set_next_instance_seq(s);
            high_water = high_water.max(s.max(1));
            prop_assert_eq!(pool.next_instance_seq(), high_water);
        }

        let restored_id = format!("{app}-inst-{restore_suffix:04}");
        let desc = GameInstanceDescriptor {
            instance_id: restored_id.clone(),
            world_id: format!("world-{restored_id}"),
            app_id: app,
            title: "Restored".to_owned(),
            host_node: "node-local".to_owned(),
            hosting_shape: HostingShape::SoloLan,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players: 0,
            max_players: 4,
            active_spectators: 0,
            last_sequence: 7,
            graph_head: [3_u8; 32],
            last_activity_ms: 1_000,
            replica_host: None,
            replica_verified_through_sequence: None,
            draining: false,
        };

        prop_assert_eq!(pool.restore_instance(desc.clone()), Ok(()));
        let expected_after = high_water.max(restore_suffix.saturating_add(1));
        prop_assert_eq!(pool.next_instance_seq(), expected_after);

        // Duplicate instance_id must fail closed.
        let dup_res = pool.restore_instance(desc);
        prop_assert_eq!(dup_res, Err(PoolError::DuplicateInstanceId(restored_id)));
    }

    #[test]
    fn pinned_permanent_instances_are_never_drained_idle_or_explicit(
        app in app_slug(),
        pin_id in "[a-z0-9_-]{3,16}",
        spawn_ms in 0_u64..1_000_000,
        advance_ms in 1_u64..10_000_000,
    ) {
        let config = InstancePoolConfig {
            idle_drain_after_ms: 1_000,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", config);
        let pinned = InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: pin_id,
            lease_id: None,
        };
        pool.register_game(test_registration(&app, 4, pinned.clone()));

        let spawned = pool.spawn_local_instance(&app, None, HostingShape::SoloLan, Some(pinned), spawn_ms);
        prop_assert!(spawned.is_ok());
        if let Ok(inst) = spawned {
            let drained = pool.drain_idle(spawn_ms.saturating_add(1_000).saturating_add(advance_ms));
            prop_assert!(drained.is_empty());
            prop_assert!(pool.instance(&inst.instance_id).is_some());

            let explicit = pool.drain_instance(&inst.instance_id);
            prop_assert_eq!(
                explicit,
                Err(PoolError::PinnedPermanentProtected(inst.instance_id.clone()))
            );
            prop_assert!(pool.instance(&inst.instance_id).is_some());
        }
    }

    #[test]
    fn autosaved_and_ephemeral_drain_emit_exact_checkpoint_hooks(
        app in app_slug(),
        interval_secs in 5_u64..3600,
        idle_limit_ms in 100_u64..60_000,
        spawn_ms in 0_u64..1_000_000,
        extra_ms in 0_u64..100_000,
    ) {
        let config = InstancePoolConfig {
            idle_drain_after_ms: idle_limit_ms,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", config);
        pool.register_game(test_registration(&app, 8, InstancePersistenceClass::Ephemeral));

        let auto_res = pool.spawn_local_instance(
            &app,
            None,
            HostingShape::SoloLan,
            Some(InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: interval_secs,
            }),
            spawn_ms,
        );
        let eph_res = pool.spawn_local_instance(
            &app,
            None,
            HostingShape::SoloLan,
            Some(InstancePersistenceClass::Ephemeral),
            spawn_ms,
        );
        prop_assert!(auto_res.is_ok());
        prop_assert!(eph_res.is_ok());

        if let (Ok(auto_inst), Ok(eph_inst)) = (auto_res, eph_res) {
            let drain_at = spawn_ms.saturating_add(idle_limit_ms).saturating_add(extra_ms);
            let victims = pool.drain_idle(drain_at);
            prop_assert_eq!(victims.len(), 2);

            let auto_entry = victims.iter().find(|(id, _)| id == &auto_inst.instance_id);
            prop_assert!(auto_entry.is_some());
            if let Some((_, hook_opt)) = auto_entry {
                prop_assert!(hook_opt.is_some());
                if let Some(hook) = hook_opt {
                    prop_assert_eq!(&hook.world_name, &auto_inst.world_id);
                    prop_assert_eq!(&hook.instance_id, &auto_inst.instance_id);
                    prop_assert_eq!(hook.last_sequence, auto_inst.last_sequence);
                    prop_assert_eq!(hook.graph_head, auto_inst.graph_head);
                }
            }

            let eph_entry = victims.iter().find(|(id, _)| id == &eph_inst.instance_id);
            prop_assert!(eph_entry.is_some());
            if let Some((_, hook_opt)) = eph_entry {
                prop_assert!(hook_opt.is_none());
            }

            prop_assert_eq!(
                pool.drain_instance(&auto_inst.instance_id),
                Err(PoolError::InstanceNotFound(auto_inst.instance_id))
            );
        }
    }

    #[test]
    fn spawn_enforces_local_cap_and_rejects_unregistered_apps(
        app in app_slug(),
        cap in 1_usize..6,
        now_ms in 0_u64..1_000_000,
    ) {
        let config = InstancePoolConfig {
            max_local_instances_per_app: cap,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", config);

        let missing = pool.spawn_local_instance(&app, None, HostingShape::SoloLan, None, now_ms);
        prop_assert_eq!(missing, Err(PoolError::UnregisteredApp(app.clone())));

        pool.register_game(test_registration(&app, 4, InstancePersistenceClass::Ephemeral));
        for _ in 0..cap {
            let spawned = pool.spawn_local_instance(&app, None, HostingShape::SoloLan, None, now_ms);
            prop_assert!(spawned.is_ok());
        }
        prop_assert_eq!(pool.instances_for_app(&app).len(), cap);

        let overflow = pool.spawn_local_instance(&app, None, HostingShape::SoloLan, None, now_ms);
        prop_assert_eq!(overflow, Err(PoolError::PoolSaturated { app_id: app }));
    }
}
