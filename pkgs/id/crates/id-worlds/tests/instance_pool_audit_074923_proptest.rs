//! Additive property-based and boundary tests for `id_worlds::instance_pool`.
//!
//! Static audit batch `id-worlds-instance-pool-audit-074923-v1` (Refs #20785).

use std::collections::BTreeSet;
use std::str::FromStr as _;

use id_worlds::instance_pool::{
    GameInstanceDescriptor, GraduationError, GraduationSnapshot, HostingShape,
    InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator, LanGameRegistration,
    ParticipantRole, PoolError, RouteTarget, ScaleDecision, SpillCursorProof,
    verify_graduation_invariants,
};
use id_worlds::world::ReplicaFreshness;
use proptest::prelude::*;

fn test_registration(
    app_id: &str,
    max_players: u32,
    supports_spectators: bool,
) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("App {app_id}"),
        max_players,
        supports_spectators,
        default_persistence: InstancePersistenceClass::Ephemeral,
        requires_cross_world_write: false,
    }
}

proptest! {
    #[test]
    fn prop_orchestrator_player_routing_balances_load_and_respects_local_cap(
        max_players in 1u32..=6,
        max_local in 1usize..=4,
        incoming in 1usize..=16,
        now_ms in 0u64..1_000_000,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: max_local,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(test_registration("arena", max_players, true));

        let total_cap = max_local.saturating_mul(usize::try_from(max_players).unwrap_or(1));
        let mut placed: usize = 0;

        for step in 0..incoming {
            let res = pool.route_participant(
                "arena",
                ParticipantRole::Player,
                0,
                100,
                now_ms.saturating_add(u64::try_from(step).unwrap_or(0)),
            );
            if step < total_cap {
                prop_assert!(
                    matches!(
                        res,
                        Ok(RouteTarget::LocalInstance { .. } | RouteTarget::SpawnedLocalInstance { .. })
                    ),
                    "expected local placement below cap, got {res:?}"
                );
                placed = placed.saturating_add(1);
            } else {
                prop_assert!(
                    matches!(res, Err(PoolError::PoolSaturated { ref app_id }) if app_id == "arena"),
                    "expected PoolSaturated beyond cap, got {res:?}"
                );
            }
        }

        let instances = pool.instances_for_app("arena");
        prop_assert!(instances.len() <= max_local);
        let mut total_players: usize = 0;
        for inst in instances {
            prop_assert!(inst.active_players <= inst.max_players);
            total_players = total_players.saturating_add(usize::try_from(inst.active_players).unwrap_or(0));
        }
        prop_assert_eq!(total_players, placed);
    }

    #[test]
    fn prop_orchestrator_spectator_replica_freshness_lag_and_divergence_fail_closed(
        primary_seq in 0u64..=1_000,
        replica_seq in 0u64..=1_100,
        max_lag in 0u64..=64,
    ) {
        let cfg = InstancePoolConfig {
            max_replica_lag_sequences: max_lag,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(test_registration("chess", 4, true));

        let spawn = pool.spawn_local_instance("chess", None, HostingShape::CommunityHub, None, 100);
        prop_assert!(spawn.is_ok());
        if let Ok(inst) = spawn {
            let upd = pool.update_instance_load(&inst.instance_id, 1, 0, primary_seq, [0x42; 32], 100);
            prop_assert!(upd.is_ok());

            let attach = pool.attach_replica(
                &inst.instance_id,
                "replica-eu-1",
                ReplicaFreshness {
                    verified_through_sequence: replica_seq,
                },
            );
            prop_assert!(attach.is_ok());

            let routed = pool.route_participant("chess", ParticipantRole::Spectator, primary_seq, 100, 200);
            let is_fresh = replica_seq <= primary_seq
                && primary_seq.saturating_sub(replica_seq) <= max_lag;
            if is_fresh {
                prop_assert!(
                    matches!(
                        routed,
                        Ok(RouteTarget::ReadReplica { ref replica_host, freshness, .. })
                        if replica_host == "replica-eu-1" && freshness.verified_through_sequence == replica_seq
                    ),
                    "expected fresh replica offload, got {routed:?}"
                );
            } else {
                prop_assert!(
                    matches!(routed, Ok(RouteTarget::LocalInstance { .. })),
                    "stale or ahead replica must fail closed to LocalInstance, got {routed:?}"
                );
            }
        }
    }

    #[test]
    fn prop_orchestrator_evaluate_scaling_protects_pinned_and_emits_autosaved_hooks(
        idle_after_ms in 1u64..=100_000,
        last_activity_ms in 0u64..=500_000,
        elapsed in 0u64..=200_000,
        seq in any::<u64>(),
        graph_head in any::<[u8; 32]>(),
    ) {
        let cfg = InstancePoolConfig {
            idle_drain_after_ms: idle_after_ms,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(test_registration("sim", 8, true));

        let eph = pool.spawn_local_instance(
            "sim",
            Some("w-eph".to_owned()),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::Ephemeral),
            last_activity_ms,
        );
        let auto = pool.spawn_local_instance(
            "sim",
            Some("w-auto".to_owned()),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: 30,
            }),
            last_activity_ms,
        );
        let pinned = pool.spawn_local_instance(
            "sim",
            Some("w-pin".to_owned()),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: "pin-1".to_owned(),
                lease_id: None,
            }),
            last_activity_ms,
        );
        prop_assert!(eph.is_ok() && auto.is_ok() && pinned.is_ok());

        if let (Ok(eph_d), Ok(auto_d), Ok(pin_d)) = (eph, auto, pinned) {
            prop_assert!(pool.update_instance_load(&eph_d.instance_id, 0, 0, seq, graph_head, last_activity_ms).is_ok());
            prop_assert!(pool.update_instance_load(&auto_d.instance_id, 0, 0, seq, graph_head, last_activity_ms).is_ok());
            prop_assert!(pool.update_instance_load(&pin_d.instance_id, 0, 0, seq, graph_head, last_activity_ms).is_ok());

            let now_ms = last_activity_ms.saturating_add(elapsed);
            let decisions = pool.evaluate_scaling("sim", seq, 100, now_ms);

            // PinnedPermanent must NEVER be proposed for idle drain.
            for dec in &decisions {
                if let ScaleDecision::DrainIdle { instance_id, .. } = dec {
                    prop_assert_ne!(instance_id, &pin_d.instance_id);
                }
            }

            if elapsed >= idle_after_ms {
                let has_eph_drain = decisions.iter().any(|d| {
                    matches!(
                        d,
                        ScaleDecision::DrainIdle { instance_id, checkpoint_hook: None }
                        if instance_id == &eph_d.instance_id
                    )
                });
                let has_auto_drain = decisions.iter().any(|d| {
                    matches!(
                        d,
                        ScaleDecision::DrainIdle { instance_id, checkpoint_hook: Some(hook) }
                        if instance_id == &auto_d.instance_id
                            && hook.world_name == "w-auto"
                            && hook.last_sequence == seq
                            && hook.graph_head == graph_head
                    )
                });
                prop_assert!(has_eph_drain, "expected Ephemeral DrainIdle without hook");
                prop_assert!(has_auto_drain, "expected AutoSaved DrainIdle with checkpoint hook");
            } else {
                prop_assert_eq!(decisions, vec![ScaleDecision::Hold]);
            }
        }
    }

    #[test]
    fn prop_restore_instance_preserves_identity_and_advances_next_seq_monotonically(
        suffix_a in 1u64..=50_000,
        suffix_b in 0u64..=50_000,
        app_id in "[a-z][a-z0-9-]{1,10}",
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let instance_id = format!("{app_id}-inst-{suffix_a:04}");
        let desc = GameInstanceDescriptor {
            instance_id: instance_id.clone(),
            world_id: format!("world-{instance_id}"),
            app_id,
            title: "Restored".to_owned(),
            host_node: "node-local".to_owned(),
            hosting_shape: HostingShape::CommunityHub,
            persistence: InstancePersistenceClass::Ephemeral,
            active_players: 0,
            max_players: 4,
            active_spectators: 0,
            last_sequence: 10,
            graph_head: [0xaa; 32],
            last_activity_ms: 500,
            replica_host: None,
            replica_verified_through_sequence: None,
            draining: false,
        };

        prop_assert!(pool.restore_instance(desc.clone()).is_ok());
        let after_restore = pool.next_instance_seq();
        prop_assert!(after_restore >= suffix_a.saturating_add(1));

        // Duplicate restore must fail closed.
        prop_assert!(matches!(
            pool.restore_instance(desc),
            Err(PoolError::DuplicateInstanceId(ref id)) if id == &instance_id
        ));

        // Monotonic watermark never regresses.
        pool.set_next_instance_seq(suffix_b);
        prop_assert!(pool.next_instance_seq() >= after_restore);
        prop_assert!(pool.next_instance_seq() >= suffix_b.max(1));
    }
}

#[test]
fn boundary_verify_graduation_invariants_all_error_variants_and_shape_aliases() {
    let mut caps = BTreeSet::new();
    caps.insert("world.read".to_owned());

    let base = GraduationSnapshot {
        world_id: "world-alpha".to_owned(),
        journal_schema: "id.journal/v1".to_owned(),
        capabilities: caps.clone(),
        shape: HostingShape::SoloLan,
    };

    let mut empty_world = base.clone();
    empty_world.world_id = "   ".to_owned();
    assert_eq!(
        verify_graduation_invariants(&empty_world, &base),
        Err(GraduationError::EmptyField { field: "world_id" })
    );

    let mut empty_schema = base.clone();
    empty_schema.journal_schema = "\t".to_owned();
    assert_eq!(
        verify_graduation_invariants(&base, &empty_schema),
        Err(GraduationError::EmptyField {
            field: "journal_schema",
        })
    );

    let mut changed_schema = base.clone();
    changed_schema.journal_schema = "id.journal/v2".to_owned();
    assert_eq!(
        verify_graduation_invariants(&base, &changed_schema),
        Err(GraduationError::JournalSchemaChanged {
            before: "id.journal/v1".to_owned(),
            after: "id.journal/v2".to_owned(),
        })
    );

    let mut changed_caps = base.clone();
    changed_caps.capabilities.insert("world.write".to_owned());
    assert_eq!(
        verify_graduation_invariants(&base, &changed_caps),
        Err(GraduationError::CapabilitiesChanged)
    );

    let aliases = [
        ("solo-lan", HostingShape::SoloLan),
        ("lan", HostingShape::SoloLan),
        ("friend-ticket", HostingShape::FriendTicket),
        ("ticket", HostingShape::FriendTicket),
        ("community-hub", HostingShape::CommunityHub),
        ("community", HostingShape::CommunityHub),
        ("hosted-backstop", HostingShape::HostedBackstop),
        ("hosted", HostingShape::HostedBackstop),
    ];
    for (raw, expected) in aliases {
        assert_eq!(HostingShape::from_str(raw), Ok(expected));
    }
    assert!(HostingShape::from_str("nonexistent-shape").is_err());
}

#[test]
fn boundary_orchestrator_fail_closed_unregistered_no_spectators_and_forged_spill_proof() {
    let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());

    assert!(matches!(
        pool.route_participant("unknown-app", ParticipantRole::Player, 0, 0, 0),
        Err(PoolError::UnregisteredApp(ref app)) if app == "unknown-app"
    ));

    pool.register_game(test_registration("private-game", 2, false));
    assert!(matches!(
        pool.route_participant("private-game", ParticipantRole::Spectator, 0, 0, 0),
        Err(PoolError::SpectatorsNotSupported(ref app)) if app == "private-game"
    ));

    assert!(matches!(
        pool.attach_replica(
            "missing-inst",
            "replica-1",
            ReplicaFreshness {
                verified_through_sequence: 1,
            },
        ),
        Err(PoolError::InstanceNotFound(ref id)) if id == "missing-inst"
    ));
    assert!(matches!(
        pool.update_instance_load("missing-inst", 1, 0, 1, [0; 32], 10),
        Err(PoolError::InstanceNotFound(ref id)) if id == "missing-inst"
    ));
    assert!(matches!(
        pool.set_instance_shape("missing-inst", HostingShape::HostedBackstop),
        Err(PoolError::InstanceNotFound(ref id)) if id == "missing-inst"
    ));

    let forged = SpillCursorProof {
        holder: "unpinned-peer".to_owned(),
        epoch: 1,
        replayed_position: 10,
        proof: vec![0x00; 64],
    };
    assert!(matches!(
        pool.register_peer_cursor_proof(forged),
        Err(PoolError::InvalidSpillCursorProof(ref holder)) if holder == "unpinned-peer"
    ));
}
