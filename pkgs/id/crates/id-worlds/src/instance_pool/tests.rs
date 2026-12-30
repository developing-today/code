#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::endpoint_ticket_for_addr;
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;

use crate::capacity_honesty::{CapacityCurve, CapacityDimension, CapacitySample};
use crate::world::ReplicaFreshness;
use crate::world::overload::OverloadLevel;
use crate::world::spill_controller::sign_cursor_proof;
use crate::world::spill_pool::READER_OBSERVATION_CYCLES;

use super::*;

fn sample_registration(app_id: &str, max_players: u32) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("Game {app_id}"),
        max_players,
        supports_spectators: true,
        default_persistence: InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: 60,
        },
        requires_cross_world_write: false,
    }
}

fn sample_endpoint_ticket(seed: u8) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)), 4433);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_eligible_peer(
    pool: &mut InstancePoolOrchestrator,
    peer_id: &str,
    key: &SigningKey,
    tip: u64,
    epoch: u64,
) {
    pool.configure_spill_peer(peer_id, key.verifying_key());
    for cycle in 0..u64::from(READER_OBSERVATION_CYCLES) {
        assert!(pool.observe_spill_peer(peer_id, cycle, true, true, true, tip, tip, 0));
    }
    let proof_bytes = sign_cursor_proof(key, peer_id, epoch, tip);
    pool.register_peer_cursor_proof(SpillCursorProof {
        holder: peer_id.to_owned(),
        epoch,
        replayed_position: tip,
        proof: proof_bytes,
    })
    .unwrap();
}

#[test]
fn load_driven_scale_out_spawns_one_to_eight_instances_and_routes_players() {
    let cfg = InstancePoolConfig {
        max_local_instances_per_app: 8,
        ..InstancePoolConfig::default()
    };
    let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
    pool.register_game(sample_registration("chess", 2));

    // Route 16 players -> should organically spawn 8 local instances (2 players each).
    for i in 0..16 {
        let target = pool
            .route_participant("chess", ParticipantRole::Player, 10, 1_000, 1_000 + i)
            .unwrap();
        if i % 2 == 0 {
            assert!(matches!(target, RouteTarget::SpawnedLocalInstance { .. }));
        } else {
            assert!(matches!(target, RouteTarget::LocalInstance { .. }));
        }
    }
    assert_eq!(pool.instances_for_app("chess").len(), 8);

    // 17th player with no spill peer fails closed with PoolSaturated.
    assert!(matches!(
        pool.route_participant("chess", ParticipantRole::Player, 10, 1_000, 2_000),
        Err(PoolError::PoolSaturated { .. })
    ));
}

#[test]
fn spectator_offload_to_fresh_replica_and_spill_under_overload_and_capacity() {
    let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
    pool.register_game(sample_registration("bomber", 4));
    let inst = pool
        .spawn_local_instance("bomber", None, HostingShape::CommunityHub, None, 1_000)
        .unwrap();
    pool.update_instance_load(&inst.instance_id, 4, 3, 100, [7u8; 32], 1_100)
        .unwrap();

    // Attach a stale replica (lag 50 > 16) -> spectator should NOT be offloaded to stale replica.
    pool.attach_replica(
        &inst.instance_id,
        "replica-stale",
        ReplicaFreshness {
            verified_through_sequence: 50,
        },
    )
    .unwrap();
    let route_stale = pool
        .route_participant("bomber", ParticipantRole::Spectator, 100, 1_200, 1_200)
        .unwrap();
    assert!(matches!(route_stale, RouteTarget::LocalInstance { .. }));

    // Refresh replica within lag bound (lag 4 <= 16) -> spectator routes to ReadReplica!
    pool.attach_replica(
        &inst.instance_id,
        "replica-fresh",
        ReplicaFreshness {
            verified_through_sequence: 96,
        },
    )
    .unwrap();
    let route_fresh = pool
        .route_participant("bomber", ParticipantRole::Spectator, 100, 1_300, 1_300)
        .unwrap();
    assert!(matches!(
        route_fresh,
        RouteTarget::ReadReplica {
            ref replica_host,
            freshness: ReplicaFreshness {
                verified_through_sequence: 96
            },
            ..
        } if replica_host == "replica-fresh"
    ));

    // Configure an authenticated spill peer + reject forged cursor proof.
    let peer_key = SigningKey::from_bytes(&[42u8; 32]);
    let rogue_key = SigningKey::from_bytes(&[43u8; 32]);
    pool.configure_spill_peer("peer-online-1", peer_key.verifying_key());
    let forged = sign_cursor_proof(&rogue_key, "peer-online-1", 1, 100);
    assert!(matches!(
        pool.register_peer_cursor_proof(SpillCursorProof {
            holder: "peer-online-1".to_owned(),
            epoch: 1,
            replayed_position: 100,
            proof: forged,
        }),
        Err(PoolError::InvalidSpillCursorProof(_))
    ));
    make_eligible_peer(&mut pool, "peer-online-1", &peer_key, 100, 1);

    // Raise OverloadLevel::Critical + CapacityCurve AtCap -> triggers SpillToPeer!
    pool.set_overload_level(OverloadLevel::Critical);
    pool.set_capacity_curves(vec![CapacityCurve {
        dimension: CapacityDimension::Members,
        cap: 100,
        samples: vec![
            CapacitySample {
                at_unix: 1_200,
                value: 92,
            },
            CapacitySample {
                at_unix: 1_300,
                value: 98,
            },
        ],
    }]);

    let decisions = pool.evaluate_scaling("bomber", 100, 1_300, 1_300);
    assert!(decisions.iter().any(|d| matches!(
        d,
        ScaleDecision::RouteSpectatorsToReplica {
            replica_host,
            verified_through_sequence: 96,
            ..
        } if replica_host == "replica-fresh"
    )));
    assert!(decisions.iter().any(|d| matches!(
        d,
        ScaleDecision::SpillToPeer { target_host, .. } if target_host == "peer-online-1"
    )));

    let spilled = pool
        .route_participant("bomber", ParticipantRole::Player, 100, 1_300, 1_300)
        .unwrap();
    assert!(matches!(
        spilled,
        RouteTarget::SpilledPeer { target_host, .. } if target_host == "peer-online-1"
    ));
}

#[test]
fn drain_idle_protects_pinned_permanent_and_emits_checkpoint_hook_for_autosaved() {
    let cfg = InstancePoolConfig {
        idle_drain_after_ms: 10_000,
        ..InstancePoolConfig::default()
    };
    let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
    pool.register_game(sample_registration("roguelike", 4));

    let eph = pool
        .spawn_local_instance(
            "roguelike",
            Some("world-eph".to_owned()),
            HostingShape::SoloLan,
            Some(InstancePersistenceClass::Ephemeral),
            1_000,
        )
        .unwrap();
    let auto = pool
        .spawn_local_instance(
            "roguelike",
            Some("world-auto".to_owned()),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: 30,
            }),
            1_000,
        )
        .unwrap();
    let pinned = pool
        .spawn_local_instance(
            "roguelike",
            Some("world-perm".to_owned()),
            HostingShape::HostedBackstop,
            Some(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: "pin-tournament-2026".to_owned(),
                lease_id: Some("lease-7".to_owned()),
            }),
            1_000,
        )
        .unwrap();

    // Advance sequence on AutoSaved so we verify DrainCheckpointHook captures it.
    pool.update_instance_load(&auto.instance_id, 0, 0, 42, [0xab; 32], 1_000)
        .unwrap();

    // Explicit drain of PinnedPermanent refuses fail-closed.
    assert!(matches!(
        pool.drain_instance(&pinned.instance_id),
        Err(PoolError::PinnedPermanentProtected(_))
    ));

    let drained = pool.drain_idle(20_000);
    assert_eq!(drained.len(), 2);

    // Ephemeral drained with no checkpoint hook.
    let eph_entry = drained
        .iter()
        .find(|(id, _)| id == &eph.instance_id)
        .unwrap();
    assert!(eph_entry.1.is_none());

    // AutoSaved drained WITH DrainCheckpointHook carrying world_name, last_sequence, graph_head.
    let auto_entry = drained
        .iter()
        .find(|(id, _)| id == &auto.instance_id)
        .unwrap();
    let hook = auto_entry.1.as_ref().unwrap();
    assert_eq!(hook.world_name, "world-auto");
    assert_eq!(hook.last_sequence, 42);
    assert_eq!(hook.graph_head, [0xab; 32]);

    // PinnedPermanent survived idle drain completely intact!
    assert!(pool.instance(&pinned.instance_id).is_some());
    assert!(pool.instance(&eph.instance_id).is_none());
    assert!(pool.instance(&auto.instance_id).is_none());
}

#[test]
fn lan_host_controller_mints_ticket_upgrades_path_and_graduates_shape_with_invariants() {
    let key = SigningKey::from_bytes(&[77u8; 32]);
    let mut ctrl = LanGameHostController::new("lan-laptop", InstancePoolConfig::default());

    let mut caps = BTreeSet::new();
    caps.insert("world.read".to_owned());
    caps.insert("world.write".to_owned());

    let hosted = ctrl
        .host_game_on_lan(
            LanHostRequest {
                registration: sample_registration("chess", 2),
                world_id: "world-friday-chess".to_owned(),
                journal_schema: "id.journal/v1".to_owned(),
                capabilities: caps.clone(),
                endpoint_ticket: sample_endpoint_ticket(77),
                home_relay_urls: vec!["https://relay.lan-club.example:3340".to_owned()],
                lan_addrs: vec![SocketAddr::new(
                    IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)),
                    4433,
                )],
                facts_hash: *blake3::hash(b"chess-rules").as_bytes(),
                hosting_shape: HostingShape::SoloLan,
                persistence: Some(InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id: "pin-friday-chess".to_owned(),
                    lease_id: None,
                }),
                ttl_ms: 120_000,
                initial_path: ConnectionPathKind::EncryptedRelay,
            },
            &key,
            5_000,
        )
        .unwrap();

    assert_eq!(hosted.instance.world_id, "world-friday-chess");
    assert_eq!(ctrl.directory().len(), 1);
    assert!(hosted.ticket.verify(Some(6_000)).is_ok());

    // Record relay -> LAN direct upgrade.
    let telemetry = ctrl
        .observe_instance_path(
            &hosted.instance.instance_id,
            ConnectionPathKind::LanDirect,
            Some(1),
            Some("192.168.1.77:4433".to_owned()),
            6_500,
        )
        .unwrap();
    assert_eq!(telemetry.current_path, Some(ConnectionPathKind::LanDirect));
    assert_eq!(telemetry.direct_upgrade_count, 1);

    // Graduate SoloLan -> FriendTicket -> CommunityHub -> HostedBackstop preserving world_id/caps.
    let mut current = hosted;
    for next_shape in [
        HostingShape::FriendTicket,
        HostingShape::CommunityHub,
        HostingShape::HostedBackstop,
    ] {
        current = ctrl
            .graduate_instance_shape(
                &current.instance.instance_id,
                next_shape,
                vec!["https://relay.hosted.example:3340".to_owned()],
                120_000,
                &key,
                10_000,
            )
            .unwrap();
        assert_eq!(current.instance.world_id, "world-friday-chess");
        assert_eq!(current.instance.hosting_shape, next_shape);
        assert_eq!(current.graduation_snapshot.capabilities, caps);
        assert!(current.instance.persistence.is_pinned_permanent());
        assert!(current.ticket.verify(Some(11_000)).is_ok());
    }

    // Verify verify_graduation_invariants fails closed if world_id or caps drift.
    let mut bad_after = current.graduation_snapshot.clone();
    bad_after.world_id = "world-different".to_owned();
    assert!(matches!(
        verify_graduation_invariants(&current.graduation_snapshot, &bad_after),
        Err(GraduationError::WorldIdChanged { .. })
    ));
}

#[test]
fn restore_instance_preserves_exact_ids_and_replica_metadata_and_rejects_duplicates() {
    let mut pool = InstancePoolOrchestrator::new("node-a", InstancePoolConfig::default());
    pool.register_game(sample_registration("chess", 2));
    let inst1 = pool
        .spawn_local_instance(
            "chess",
            Some("w-1".to_owned()),
            HostingShape::SoloLan,
            None,
            1_000,
        )
        .unwrap();
    let inst2 = pool
        .spawn_local_instance(
            "chess",
            Some("w-2".to_owned()),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: "pin-2".to_owned(),
                lease_id: None,
            }),
            1_100,
        )
        .unwrap();
    pool.attach_replica(
        &inst2.instance_id,
        "replica-eu",
        ReplicaFreshness {
            verified_through_sequence: 12,
        },
    )
    .unwrap();
    let saved_inst2 = pool.instance(&inst2.instance_id).unwrap().clone();
    assert_eq!(inst1.instance_id, "chess-inst-0001");
    assert_eq!(saved_inst2.instance_id, "chess-inst-0002");

    // Rehydrate a fresh pool with ONLY inst2 (after inst1 was drained).
    let mut restored = InstancePoolOrchestrator::new("node-a", InstancePoolConfig::default());
    restored.restore_instance(saved_inst2.clone()).unwrap();
    // Duplicate restore fails closed.
    assert!(matches!(
        restored.restore_instance(saved_inst2),
        Err(PoolError::DuplicateInstanceId(id)) if id == "chess-inst-0002"
    ));

    let fetched = restored.instance("chess-inst-0002").unwrap();
    assert_eq!(fetched.world_id, "w-2");
    assert_eq!(fetched.replica_host.as_deref(), Some("replica-eu"));
    assert_eq!(fetched.replica_verified_through_sequence, Some(12));
    assert!(fetched.persistence.is_pinned_permanent());

    // Next spawned instance gets 0003, never colliding with 0002!
    let inst3 = restored
        .spawn_local_instance("chess", None, HostingShape::SoloLan, None, 2_000)
        .unwrap();
    assert_eq!(inst3.instance_id, "chess-inst-0003");
}

#[test]
fn lan_host_and_graduate_are_atomic_on_error_and_scaling_rejects_ahead_replica_and_critical_spawn()
{
    let key = SigningKey::from_bytes(&[81u8; 32]);
    let mut ctrl = LanGameHostController::new("lan-atomic", InstancePoolConfig::default());
    let mut caps = BTreeSet::new();
    caps.insert("world.read".to_owned());

    // 1. host_game_on_lan with ttl_ms = 0 leaves 0 orphaned instances in ctrl.pool().
    let bad_ttl_err = ctrl.host_game_on_lan(
        LanHostRequest {
            registration: sample_registration("chess", 2),
            world_id: "world-bad-ttl".to_owned(),
            journal_schema: "id.journal/v1".to_owned(),
            capabilities: caps.clone(),
            endpoint_ticket: sample_endpoint_ticket(81),
            home_relay_urls: vec!["https://relay.example:3340".to_owned()],
            lan_addrs: Vec::new(),
            facts_hash: [1u8; 32],
            hosting_shape: HostingShape::SoloLan,
            persistence: None,
            ttl_ms: 0,
            initial_path: ConnectionPathKind::EncryptedRelay,
        },
        &key,
        5_000,
    );
    assert!(bad_ttl_err.is_err());
    assert_eq!(ctrl.pool().instances().len(), 0);
    assert_eq!(ctrl.hosted_games().len(), 0);

    // Empty journal_schema also rejected atomically at host time.
    let bad_schema_err = ctrl.host_game_on_lan(
        LanHostRequest {
            registration: sample_registration("chess", 2),
            world_id: "world-bad-schema".to_owned(),
            journal_schema: "   ".to_owned(),
            capabilities: caps.clone(),
            endpoint_ticket: sample_endpoint_ticket(81),
            home_relay_urls: vec!["https://relay.example:3340".to_owned()],
            lan_addrs: Vec::new(),
            facts_hash: [1u8; 32],
            hosting_shape: HostingShape::SoloLan,
            persistence: None,
            ttl_ms: 60_000,
            initial_path: ConnectionPathKind::EncryptedRelay,
        },
        &key,
        5_000,
    );
    assert!(bad_schema_err.is_err());
    assert_eq!(ctrl.pool().instances().len(), 0);

    // 2. Host a valid game, then attempt graduate_instance_shape with ttl_ms = 0 -> zero split-brain!
    let hosted = ctrl
        .host_game_on_lan(
            LanHostRequest {
                registration: sample_registration("chess", 2),
                world_id: "world-good".to_owned(),
                journal_schema: "id.journal/v1".to_owned(),
                capabilities: caps,
                endpoint_ticket: sample_endpoint_ticket(81),
                home_relay_urls: vec!["https://relay.example:3340".to_owned()],
                lan_addrs: Vec::new(),
                facts_hash: [2u8; 32],
                hosting_shape: HostingShape::SoloLan,
                persistence: None,
                ttl_ms: 60_000,
                initial_path: ConnectionPathKind::EncryptedRelay,
            },
            &key,
            5_000,
        )
        .unwrap();
    let grad_err = ctrl.graduate_instance_shape(
        &hosted.instance.instance_id,
        HostingShape::HostedBackstop,
        vec!["https://relay.example:3340".to_owned()],
        0,
        &key,
        6_000,
    );
    assert!(grad_err.is_err());
    assert_eq!(
        ctrl.pool()
            .instance(&hosted.instance.instance_id)
            .unwrap()
            .hosting_shape,
        HostingShape::SoloLan
    );
    assert_eq!(
        ctrl.hosted_game(&hosted.instance.instance_id)
            .unwrap()
            .instance
            .hosting_shape,
        HostingShape::SoloLan
    );

    // 3. Diverged-ahead replica (verified_through_sequence > last_sequence) MUST NOT be treated as fresh.
    let mut pool = InstancePoolOrchestrator::new("node-fresh", InstancePoolConfig::default());
    pool.register_game(sample_registration("arena", 4));
    let inst = pool
        .spawn_local_instance("arena", None, HostingShape::CommunityHub, None, 1_000)
        .unwrap();
    pool.update_instance_load(&inst.instance_id, 2, 0, 20, [3u8; 32], 1_100)
        .unwrap();
    pool.attach_replica(
        &inst.instance_id,
        "replica-ahead",
        ReplicaFreshness {
            verified_through_sequence: 9_999,
        },
    )
    .unwrap();
    let route = pool
        .route_participant("arena", ParticipantRole::Spectator, 20, 1_200, 1_200)
        .unwrap();
    assert!(
        matches!(route, RouteTarget::LocalInstance { .. }),
        "diverged-ahead replica must be rejected fail-closed"
    );

    // 4. Under OverloadLevel::Critical with no open slot and no spill peer, route_participant fails closed
    //    with PoolSaturated instead of spawning a new local instance.
    let mut crit_pool = InstancePoolOrchestrator::new("node-crit", InstancePoolConfig::default());
    crit_pool.register_game(sample_registration("chess", 2));
    crit_pool.set_overload_level(OverloadLevel::Critical);
    assert!(matches!(
        crit_pool.route_participant("chess", ParticipantRole::Player, 10, 1_000, 1_000),
        Err(PoolError::PoolSaturated { .. })
    ));
    assert_eq!(crit_pool.instances().len(), 0);

    // 5. spill_peer_status reports configured peers even before any cursor proof is registered.
    let peer_key = SigningKey::from_bytes(&[82u8; 32]);
    crit_pool.configure_spill_peer("peer-unproven", peer_key.verifying_key());
    assert_eq!(
        crit_pool.spill_peer_status(10),
        vec![("peer-unproven".to_owned(), false)]
    );
    make_eligible_peer(&mut crit_pool, "peer-unproven", &peer_key, 10, 1);
    assert_eq!(
        crit_pool.spill_peer_status(10),
        vec![("peer-unproven".to_owned(), true)]
    );
}
