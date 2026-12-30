//! Integration tests for `id_worlds::instance_pool::scaling` local spawning,
//! saturation, participant routing, idle draining, and pinned-permanent protection (Refs #6285).

use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration, ParticipantRole, PoolError, RouteTarget, ScaleDecision,
};

fn chess_registration(max_players: u32, supports_spectators: bool) -> LanGameRegistration {
    LanGameRegistration {
        app_id: String::from("chess"),
        title: String::from("Chess"),
        max_players,
        supports_spectators,
        default_persistence: InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 60,
        },
        requires_cross_world_write: false,
    }
}

#[test]
fn spawn_local_instance_enforces_registration_and_local_cap() -> Result<(), PoolError> {
    let mut cfg = InstancePoolConfig::default();
    cfg.max_local_instances_per_app = 2;
    let mut pool = InstancePoolOrchestrator::new("node-local-1", cfg);
    assert_eq!(pool.local_node_id(), "node-local-1");
    assert_eq!(pool.next_instance_seq(), 1);

    assert_eq!(
        pool.spawn_local_instance("missing-app", None, HostingShape::CommunityHub, None, 1_000),
        Err(PoolError::UnregisteredApp(String::from("missing-app")))
    );

    pool.register_game(chess_registration(2, true));
    let first = pool.spawn_local_instance("chess", None, HostingShape::CommunityHub, None, 1_000)?;
    let second = pool.spawn_local_instance("chess", None, HostingShape::CommunityHub, None, 1_100)?;
    assert_ne!(first.instance_id, second.instance_id);
    assert_eq!(pool.instances_for_app("chess").len(), 2);

    assert_eq!(
        pool.spawn_local_instance("chess", None, HostingShape::CommunityHub, None, 1_200),
        Err(PoolError::PoolSaturated {
            app_id: String::from("chess"),
        })
    );
    Ok(())
}

#[test]
fn route_participant_spawns_scales_and_rejects_unsupported_spectators() -> Result<(), PoolError> {
    let mut cfg = InstancePoolConfig::default();
    cfg.max_local_instances_per_app = 2;
    let mut pool = InstancePoolOrchestrator::new("node-local-2", cfg);
    pool.register_game(chess_registration(1, false));

    // Spectator rejected when app does not support spectators.
    assert_eq!(
        pool.route_participant("chess", ParticipantRole::Spectator, 10, 1_800_000_000, 1_000),
        Err(PoolError::SpectatorsNotSupported(String::from("chess")))
    );

    // First player spawns a local instance.
    let target1 = pool.route_participant(
        "chess",
        ParticipantRole::Player,
        10,
        1_800_000_000,
        1_000,
    )?;
    let RouteTarget::SpawnedLocalInstance {
        instance_id: inst1, ..
    } = target1
    else {
        return Err(PoolError::InstanceNotFound(String::from(
            "expected spawned instance",
        )));
    };
    pool.update_instance_load(&inst1, 1, 0, 10, [1u8; 32], 1_050)?;

    // Second player spawns a second local instance because inst1 is at 100% capacity.
    let target2 = pool.route_participant(
        "chess",
        ParticipantRole::Player,
        11,
        1_800_000_001,
        1_100,
    )?;
    let RouteTarget::SpawnedLocalInstance {
        instance_id: inst2, ..
    } = target2
    else {
        return Err(PoolError::InstanceNotFound(String::from(
            "expected second spawned instance",
        )));
    };
    pool.update_instance_load(&inst2, 1, 0, 11, [2u8; 32], 1_150)?;

    // Third player hits PoolSaturated when no spill peers are configured.
    assert_eq!(
        pool.route_participant(
            "chess",
            ParticipantRole::Player,
            12,
            1_800_000_002,
            1_200,
        ),
        Err(PoolError::PoolSaturated {
            app_id: String::from("chess"),
        })
    );
    Ok(())
}

#[test]
fn drain_protects_pinned_permanent_and_emits_checkpoint_hook_for_autosaved() -> Result<(), PoolError>
{
    let mut cfg = InstancePoolConfig::default();
    cfg.idle_drain_after_ms = 5_000;
    let mut pool = InstancePoolOrchestrator::new("node-local-3", cfg);
    pool.register_game(chess_registration(4, true));

    let autosaved = pool.spawn_local_instance(
        "chess",
        Some(String::from("world-autosaved")),
        HostingShape::CommunityHub,
        Some(InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 30,
        }),
        1_000,
    )?;
    let pinned = pool.spawn_local_instance(
        "chess",
        Some(String::from("world-pinned")),
        HostingShape::HostedBackstop,
        Some(InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: String::from("pin-1"),
            lease_id: None,
        }),
        1_000,
    )?;

    // PinnedPermanent cannot be force-drained.
    assert_eq!(
        pool.drain_instance(&pinned.instance_id),
        Err(PoolError::PinnedPermanentProtected(
            pinned.instance_id.clone()
        ))
    );

    // Idle evaluation after idle_drain_after_ms proposes draining only the AutoSaved instance.
    let decisions = pool.evaluate_scaling("chess", 0, 1_800_000_010, 10_000);
    assert!(decisions.iter().any(|d| matches!(
        d,
        ScaleDecision::DrainIdle {
            instance_id,
            checkpoint_hook: Some(_),
        } if instance_id == &autosaved.instance_id
    )));

    let drained = pool.drain_idle(10_000);
    assert_eq!(drained.len(), 1);
    assert_eq!(drained[0].0, autosaved.instance_id);
    assert!(drained[0].1.is_some());
    assert!(pool.instance(&pinned.instance_id).is_some());
    assert!(pool.instance(&autosaved.instance_id).is_none());
    Ok(())
}
