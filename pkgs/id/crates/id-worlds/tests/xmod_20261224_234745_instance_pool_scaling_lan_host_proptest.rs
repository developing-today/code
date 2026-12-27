//! Cross-module property-based tests for `instance_pool::scaling` and
//! `instance_pool::lan_host` (`Refs #20785`).
//!
//! Producer: Gemini (generic runtime name) | Run: 2026-12-24T23:47:45-06:00 / 2026-12-25T05:47:45Z
//! Seed: Gemini|2026-12-24T23:47:45-06:00|2026-12-25T05:47:45Z

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_worlds::instance_pool::{
    GraduationError, HostingShape, InstancePersistenceClass, InstancePoolConfig,
    InstancePoolOrchestrator, LanGameHostController, LanGameRegistration, LanHostError,
    LanHostRequest, ParticipantRole, PoolError, RouteTarget, ScaleDecision, SpillCursorProof,
};
use id_worlds::world::ReplicaFreshness;
use id_worlds::world::spill_controller::sign_cursor_proof;
use id_worlds::world::spill_pool::READER_OBSERVATION_CYCLES;
use proptest::prelude::*;

/// A real iroh endpoint ticket, built the way `instance_pool`'s own
/// production tests build one: `Shape2Ticket::sign` parses the embedded
/// endpoint ticket on current main, so a placeholder string is refused
/// ("invalid endpoint ticket: invalid symbol at 0").
fn sample_endpoint_ticket(seed: u8) -> String {
    let secret = iroh_base::SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)), 4433);
    let addr = iroh::EndpointAddr::from_parts(secret.public(), [iroh::TransportAddr::Ip(sock)]);
    id_sync::lan_ticket::endpoint_ticket_for_addr(addr)
}

fn test_registration(
    app_id: &str,
    max_players: u32,
    supports_spectators: bool,
    default_persistence: InstancePersistenceClass,
) -> LanGameRegistration {
    LanGameRegistration {
        app_id: app_id.to_owned(),
        title: format!("Title {app_id}"),
        max_players: max_players.max(1),
        supports_spectators,
        default_persistence,
        requires_cross_world_write: false,
    }
}

proptest! {
    #[test]
    fn instance_pool_spawn_cap_and_monotonic_seq_invariants(
        app_id in "[a-z][a-z0-9_-]{1,12}",
        cap in 1usize..6,
        attempted_regress in 0u64..10,
        now_ms in 1u64..100_000,
    ) {
        let cfg = InstancePoolConfig {
            max_local_instances_per_app: cap,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);

        // Unregistered app fails closed.
        prop_assert_eq!(
            pool.spawn_local_instance(&app_id, None, HostingShape::SoloLan, None, now_ms),
            Err(PoolError::UnregisteredApp(app_id.clone()))
        );

        pool.register_game(test_registration(
            &app_id,
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let mut prev_seq = pool.next_instance_seq();
        for _ in 0..cap {
            let spawned = pool.spawn_local_instance(
                &app_id,
                None,
                HostingShape::CommunityHub,
                None,
                now_ms,
            );
            prop_assert!(spawned.is_ok());
            let cur_seq = pool.next_instance_seq();
            prop_assert!(cur_seq > prev_seq);
            prev_seq = cur_seq;
        }

        // Attempting to regress sequence number never lowers watermark.
        pool.set_next_instance_seq(attempted_regress);
        prop_assert!(pool.next_instance_seq() >= prev_seq);

        // Once at cap, another spawn fails closed with PoolSaturated.
        prop_assert_eq!(
            pool.spawn_local_instance(&app_id, None, HostingShape::CommunityHub, None, now_ms),
            Err(PoolError::PoolSaturated { app_id })
        );
    }

    #[test]
    fn instance_pool_pinned_permanent_never_evicted_and_autosaved_emits_hook(
        idle_after_ms in 100u64..10_000,
        start_ms in 1u64..10_000,
        checkpoint_interval in 5u64..600,
        seq_num in 1u64..1_000,
    ) {
        let cfg = InstancePoolConfig {
            idle_drain_after_ms: idle_after_ms,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(test_registration(
            "arcade",
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let eph = match pool.spawn_local_instance(
            "arcade",
            Some(String::from("world-eph")),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::Ephemeral),
            start_ms,
        ) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("spawn eph failed: {err}"))),
        };
        let auto = match pool.spawn_local_instance(
            "arcade",
            Some(String::from("world-auto")),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::AutoSaved {
                checkpoint_interval_secs: checkpoint_interval,
            }),
            start_ms,
        ) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("spawn auto failed: {err}"))),
        };
        let pinned = match pool.spawn_local_instance(
            "arcade",
            Some(String::from("world-pinned")),
            HostingShape::CommunityHub,
            Some(InstancePersistenceClass::PinnedPermanent {
                gc_pin_id: String::from("pin-1"),
                lease_id: Some(String::from("lease-1")),
            }),
            start_ms,
        ) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("spawn pinned failed: {err}"))),
        };

        let head = [0xAB; 32];
        let _ = pool.update_instance_load(&auto.instance_id, 0, 0, seq_num, head, start_ms);

        let after_idle = start_ms.saturating_add(idle_after_ms);
        let decisions = pool.evaluate_scaling("arcade", seq_num, 1_000, after_idle);
        for d in &decisions {
            if let ScaleDecision::DrainIdle { instance_id, .. } = d {
                prop_assert_ne!(instance_id, &pinned.instance_id);
            }
        }

        let drained = pool.drain_idle(after_idle);
        // PinnedPermanent must survive drain_idle.
        prop_assert!(pool.instance(&pinned.instance_id).is_some());
        prop_assert!(pool.instance(&eph.instance_id).is_none());
        prop_assert!(pool.instance(&auto.instance_id).is_none());

        let auto_hook = drained
            .iter()
            .find(|(id, _)| id == &auto.instance_id)
            .and_then(|(_, hook)| hook.as_ref());
        match auto_hook {
            Some(hook) => {
                prop_assert_eq!(&hook.world_name, "world-auto");
                prop_assert_eq!(hook.last_sequence, seq_num);
                prop_assert_eq!(hook.graph_head, head);
            }
            None => return Err(TestCaseError::fail("AutoSaved drain must emit checkpoint hook")),
        }
        let eph_hook = drained
            .iter()
            .find(|(id, _)| id == &eph.instance_id)
            .and_then(|(_, hook)| hook.as_ref());
        prop_assert!(eph_hook.is_none());
    }

    #[test]
    fn instance_pool_spectator_replica_freshness_and_divergence_bounds(
        max_lag in 0u64..32,
        primary_seq in 32u64..1_000,
        replica_seq in 0u64..1_050,
    ) {
        let cfg = InstancePoolConfig {
            max_replica_lag_sequences: max_lag,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        pool.register_game(test_registration(
            "chess",
            2,
            true,
            InstancePersistenceClass::Ephemeral,
        ));
        let inst = match pool.spawn_local_instance(
            "chess",
            None,
            HostingShape::CommunityHub,
            None,
            100,
        ) {
            Ok(d) => d,
            Err(err) => return Err(TestCaseError::fail(format!("spawn failed: {err}"))),
        };
        let _ = pool.update_instance_load(&inst.instance_id, 1, 0, primary_seq, [1u8; 32], 100);
        let _ = pool.attach_replica(
            &inst.instance_id,
            "replica-1",
            ReplicaFreshness {
                verified_through_sequence: replica_seq,
            },
        );

        let target = pool.route_participant(
            "chess",
            ParticipantRole::Spectator,
            primary_seq,
            1_000,
            200,
        );
        let expected_fresh = replica_seq <= primary_seq
            && primary_seq.saturating_sub(replica_seq) <= max_lag;
        match target {
            Ok(RouteTarget::ReadReplica {
                replica_host,
                freshness,
                ..
            }) => {
                prop_assert!(expected_fresh);
                prop_assert_eq!(replica_host, "replica-1");
                prop_assert_eq!(freshness.verified_through_sequence, replica_seq);
            }
            Ok(RouteTarget::LocalInstance { instance_id, .. }) => {
                prop_assert!(!expected_fresh);
                prop_assert_eq!(instance_id, inst.instance_id);
            }
            other => {
                return Err(TestCaseError::fail(format!(
                    "unexpected spectator route target: {other:?}"
                )));
            }
        }
    }

    #[test]
    fn instance_pool_spill_cursor_proof_authentication_fail_closed(
        key_seed in 1u8..250,
        epoch in 1u64..500,
        replayed_position in 1u64..1_000,
        extra_lag in 0u64..40,
        max_lag in 0u64..20,
    ) {
        let cfg = InstancePoolConfig {
            max_spill_catch_up_lag: max_lag,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-local", cfg);
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[key_seed.wrapping_add(1); 32]);

        pool.configure_spill_peer("peer-a", key.verifying_key());

        // Forged/wrong-key proof must fail closed.
        let bad_sig = sign_cursor_proof(&wrong_key, "peer-a", epoch, replayed_position);
        let bad_proof = SpillCursorProof {
            holder: String::from("peer-a"),
            epoch,
            replayed_position,
            proof: bad_sig,
        };
        prop_assert_eq!(
            pool.register_peer_cursor_proof(bad_proof),
            Err(PoolError::InvalidSpillCursorProof(String::from("peer-a")))
        );

        // Valid proof from pinned key is accepted.
        let good_sig = sign_cursor_proof(&key, "peer-a", epoch, replayed_position);
        let good_proof = SpillCursorProof {
            holder: String::from("peer-a"),
            epoch,
            replayed_position,
            proof: good_sig,
        };
        prop_assert!(pool.register_peer_cursor_proof(good_proof).is_ok());

        let journal_tip = replayed_position.saturating_add(extra_lag);
        // Eligibility on current main also requires the reader-join
        // observation window: `READER_OBSERVATION_CYCLES` consecutive
        // within-bound observations (see `PoolMember::eligible` and
        // `instance_pool`'s own `make_eligible_peer` test helper). A single
        // observation never makes a peer eligible.
        for cycle in 1..=u64::from(READER_OBSERVATION_CYCLES) {
            let _ = pool.observe_spill_peer(
                "peer-a",
                cycle,
                true,
                true,
                true,
                replayed_position,
                journal_tip,
                1,
            );
        }
        let status = pool.spill_peer_status(journal_tip);
        prop_assert_eq!(status.len(), 1);
        if let Some((peer, eligible)) = status.first() {
            prop_assert_eq!(peer, "peer-a");
            prop_assert_eq!(*eligible, extra_lag <= max_lag);
        }
    }

    #[test]
    fn lan_host_controller_atomic_validation_and_graduation_invariants(
        world_id in "[a-z][a-z0-9_-]{2,14}",
        key_seed in 1u8..250,
        now_ms in 1_000u64..100_000,
    ) {
        let mut ctrl = LanGameHostController::new("node-lan", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[key_seed; 32]);

        let mut caps = BTreeSet::new();
        caps.insert(String::from("world.read"));
        caps.insert(String::from("world.write"));

        // Empty world_id fails atomically without mutating pool or hosted map.
        let bad_req = LanHostRequest {
            registration: test_registration(
                "roguelike",
                4,
                true,
                InstancePersistenceClass::Ephemeral,
            ),
            world_id: String::from("   "),
            journal_schema: String::from("id.journal/v1"),
            capabilities: caps.clone(),
            endpoint_ticket: sample_endpoint_ticket(key_seed),
            home_relay_urls: Vec::new(),
            lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9001)],
            facts_hash: [0x22; 32],
            hosting_shape: HostingShape::SoloLan,
            persistence: None,
            ttl_ms: 60_000,
            initial_path: ConnectionPathKind::LanDirect,
        };
        prop_assert_eq!(
            ctrl.host_game_on_lan(bad_req, &key, now_ms),
            Err(LanHostError::Graduation(GraduationError::EmptyField {
                field: "world_id",
            }))
        );
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.pool().instances().is_empty());

        // Valid request hosts and graduates while preserving world_id, schema, and caps.
        let good_req = LanHostRequest {
            registration: test_registration(
                "roguelike",
                4,
                true,
                InstancePersistenceClass::Ephemeral,
            ),
            world_id: world_id.clone(),
            journal_schema: String::from("id.journal/v1"),
            capabilities: caps.clone(),
            endpoint_ticket: sample_endpoint_ticket(key_seed),
            home_relay_urls: Vec::new(),
            lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9001)],
            facts_hash: [0x22; 32],
            hosting_shape: HostingShape::SoloLan,
            persistence: None,
            ttl_ms: 60_000,
            initial_path: ConnectionPathKind::LanDirect,
        };
        let hosted = match ctrl.host_game_on_lan(good_req, &key, now_ms) {
            Ok(h) => h,
            Err(err) => return Err(TestCaseError::fail(format!("host_game_on_lan failed: {err}"))),
        };
        prop_assert_eq!(&hosted.instance.world_id, &world_id);
        prop_assert_eq!(hosted.instance.hosting_shape, HostingShape::SoloLan);

        let graduated = match ctrl.graduate_instance_shape(
            &hosted.instance.instance_id,
            HostingShape::FriendTicket,
            Vec::new(),
            60_000,
            &key,
            now_ms.saturating_add(1_000),
        ) {
            Ok(g) => g,
            Err(err) => {
                return Err(TestCaseError::fail(format!(
                    "graduate_instance_shape failed: {err}"
                )));
            }
        };
        prop_assert_eq!(graduated.instance.hosting_shape, HostingShape::FriendTicket);
        prop_assert_eq!(graduated.graduation_snapshot.world_id, world_id);
        prop_assert_eq!(graduated.graduation_snapshot.journal_schema, "id.journal/v1");
        prop_assert_eq!(graduated.graduation_snapshot.capabilities, caps);
    }
}
