//! Property-based tests for [`id_worlds::instance_pool::scaling`].
//!
//! Covers monotonic instance sequence numbering, per-app local capacity caps,
//! fail-closed Ed25519 spillover cursor proof authentication, `PinnedPermanent`
//! drain protection vs `AutoSaved` checkpoint hooks, spectator routing rules,
//! and overload-driven spillover scaling decisions.

use ed25519_dalek::SigningKey;
use id_worlds::instance_pool::{
    HostingShape, InstancePersistenceClass, InstancePoolConfig, InstancePoolOrchestrator,
    LanGameRegistration, ParticipantRole, PoolError, RouteTarget, ScaleDecision, SpillCursorProof,
};
use id_worlds::world::overload::OverloadLevel;
use id_worlds::world::spill_controller::sign_cursor_proof;
use proptest::prelude::*;

fn make_registration(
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
    fn next_instance_seq_is_monotonic_and_never_regresses(
        seq_updates in prop::collection::vec(0_u64..100_000_u64, 1..20),
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let mut expected_min: u64 = 1;
        prop_assert_eq!(pool.next_instance_seq(), expected_min);

        for seq in seq_updates {
            pool.set_next_instance_seq(seq);
            expected_min = expected_min.max(seq.max(1));
            prop_assert_eq!(pool.next_instance_seq(), expected_min);
        }
    }

    #[test]
    fn spawn_local_instance_enforces_registration_and_per_app_cap(
        app_id in "[a-z][a-z0-9]{1,8}",
        cap in 1usize..6usize,
        max_players in 1_u32..16_u32,
        now_ms in 0_u64..1_000_000_u64,
    ) {
        let config = InstancePoolConfig {
            max_local_instances_per_app: cap,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-1", config);

        // Unregistered app must fail closed.
        let unreg = pool.spawn_local_instance(&app_id, None, HostingShape::SoloLan, None, now_ms);
        prop_assert_eq!(unreg, Err(PoolError::UnregisteredApp(app_id.clone())));

        pool.register_game(make_registration(
            &app_id,
            max_players,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let mut prev_seq = pool.next_instance_seq();
        for _ in 0..cap {
            let desc = pool
                .spawn_local_instance(&app_id, None, HostingShape::CommunityHub, None, now_ms)
                .map_err(|e| TestCaseError::fail(format!("spawn failed under cap: {e}")))?;
            prop_assert_eq!(&desc.app_id, &app_id);
            prop_assert_eq!(desc.max_players, max_players.max(1));
            prop_assert!(pool.next_instance_seq() > prev_seq);
            prev_seq = pool.next_instance_seq();
        }
        prop_assert_eq!(pool.instances_for_app(&app_id).len(), cap);

        // Next spawn exceeds cap -> PoolSaturated.
        let over = pool.spawn_local_instance(&app_id, None, HostingShape::CommunityHub, None, now_ms);
        prop_assert_eq!(over, Err(PoolError::PoolSaturated { app_id }));
    }

    #[test]
    fn register_peer_cursor_proof_accepts_pinned_key_and_fails_closed_on_forgery(
        peer_seed in any::<[u8; 32]>(),
        stranger_delta in 1_u8..=255_u8,
        epoch in 1_u64..1000_u64,
        replayed_position in 0_u64..100_000_u64,
    ) {
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut stranger_seed = peer_seed;
        stranger_seed[0] = stranger_seed[0].wrapping_add(stranger_delta);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);

        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        pool.configure_spill_peer("peer-a", peer_key.verifying_key());

        // Forged proof signed by stranger key must fail closed.
        let forged_bytes = sign_cursor_proof(&stranger_key, "peer-a", epoch, replayed_position);
        let forged = SpillCursorProof {
            holder: "peer-a".to_owned(),
            epoch,
            replayed_position,
            proof: forged_bytes,
        };
        prop_assert_eq!(
            pool.register_peer_cursor_proof(forged),
            Err(PoolError::InvalidSpillCursorProof("peer-a".to_owned()))
        );

        // Proof for unpinned holder must fail closed.
        let unpinned_bytes = sign_cursor_proof(&peer_key, "peer-unknown", epoch, replayed_position);
        let unpinned = SpillCursorProof {
            holder: "peer-unknown".to_owned(),
            epoch,
            replayed_position,
            proof: unpinned_bytes,
        };
        prop_assert_eq!(
            pool.register_peer_cursor_proof(unpinned),
            Err(PoolError::InvalidSpillCursorProof("peer-unknown".to_owned()))
        );

        // Genuine proof from pinned key succeeds.
        let valid_bytes = sign_cursor_proof(&peer_key, "peer-a", epoch, replayed_position);
        let valid = SpillCursorProof {
            holder: "peer-a".to_owned(),
            epoch,
            replayed_position,
            proof: valid_bytes,
        };
        prop_assert_eq!(pool.register_peer_cursor_proof(valid), Ok(()));
    }

    #[test]
    fn drain_idle_and_drain_instance_protect_pinned_and_emit_autosaved_hook(
        spawn_ms in 0_u64..100_000_u64,
        idle_window in 1_000_u64..50_000_u64,
        extra_ms in 0_u64..10_000_u64,
    ) {
        let config = InstancePoolConfig {
            idle_drain_after_ms: idle_window,
            ..InstancePoolConfig::default()
        };
        let mut pool = InstancePoolOrchestrator::new("node-1", config);
        pool.register_game(make_registration(
            "chess",
            2,
            true,
            InstancePersistenceClass::Ephemeral,
        ));

        let eph = pool
            .spawn_local_instance(
                "chess",
                None,
                HostingShape::CommunityHub,
                Some(InstancePersistenceClass::Ephemeral),
                spawn_ms,
            )
            .map_err(|e| TestCaseError::fail(format!("spawn eph: {e}")))?;
        let auto = pool
            .spawn_local_instance(
                "chess",
                None,
                HostingShape::CommunityHub,
                Some(InstancePersistenceClass::AutoSaved {
                    checkpoint_interval_secs: 60,
                }),
                spawn_ms,
            )
            .map_err(|e| TestCaseError::fail(format!("spawn auto: {e}")))?;
        let pinned = pool
            .spawn_local_instance(
                "chess",
                None,
                HostingShape::CommunityHub,
                Some(InstancePersistenceClass::PinnedPermanent {
                    gc_pin_id: "pin-1".to_owned(),
                    lease_id: None,
                }),
                spawn_ms,
            )
            .map_err(|e| TestCaseError::fail(format!("spawn pinned: {e}")))?;

        // Before idle window elapses, nothing drains.
        let early = pool.drain_idle(spawn_ms.saturating_add(idle_window.saturating_sub(1)));
        prop_assert!(early.is_empty());

        // At or after idle window: Ephemeral (None hook) + AutoSaved (Some hook) drain; PinnedPermanent survives.
        let drained = pool.drain_idle(spawn_ms.saturating_add(idle_window).saturating_add(extra_ms));
        prop_assert_eq!(drained.len(), 2);
        prop_assert!(pool.instance(&eph.instance_id).is_none());
        prop_assert!(pool.instance(&auto.instance_id).is_none());
        prop_assert!(pool.instance(&pinned.instance_id).is_some());

        let auto_hook = drained
            .iter()
            .find(|(id, _)| id == &auto.instance_id)
            .and_then(|(_, hook)| hook.as_ref());
        prop_assert!(auto_hook.is_some());
        if let Some(hook) = auto_hook {
            prop_assert_eq!(&hook.instance_id, &auto.instance_id);
            prop_assert_eq!(&hook.world_name, &auto.world_id);
        }

        let eph_hook = drained
            .iter()
            .find(|(id, _)| id == &eph.instance_id)
            .and_then(|(_, hook)| hook.as_ref());
        prop_assert!(eph_hook.is_none());

        // Explicit drain_instance on PinnedPermanent fails closed.
        prop_assert_eq!(
            pool.drain_instance(&pinned.instance_id),
            Err(PoolError::PinnedPermanentProtected(pinned.instance_id))
        );
    }

    #[test]
    fn route_participant_enforces_spectator_support_and_local_placement(
        supports_spectators in any::<bool>(),
        now_ms in 0_u64..100_000_u64,
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-1", InstancePoolConfig::default());
        pool.register_game(make_registration(
            "arena",
            4,
            supports_spectators,
            InstancePersistenceClass::Ephemeral,
        ));

        // Player placement spawns a local instance when none exist.
        let p_target = pool
            .route_participant("arena", ParticipantRole::Player, 0, 100, now_ms)
            .map_err(|e| TestCaseError::fail(format!("route player: {e}")))?;
        prop_assert!(matches!(p_target, RouteTarget::SpawnedLocalInstance { .. }), "expected SpawnedLocalInstance");

        // Spectator placement respects supports_spectators flag.
        let s_res = pool.route_participant("arena", ParticipantRole::Spectator, 0, 100, now_ms);
        if supports_spectators {
            prop_assert!(matches!(s_res, Ok(RouteTarget::LocalInstance { .. })), "expected LocalInstance");
        } else {
            prop_assert_eq!(s_res, Err(PoolError::SpectatorsNotSupported("arena".to_owned())));
        }
    }

    #[test]
    fn evaluate_scaling_spills_to_authenticated_peer_under_overload(
        peer_seed in any::<[u8; 32]>(),
        journal_tip in 10_u64..500_u64,
    ) {
        let peer_key = SigningKey::from_bytes(&peer_seed);
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        pool.register_game(make_registration(
            "raid",
            4,
            true,
            InstancePersistenceClass::Ephemeral,
        ));
        pool.configure_spill_peer("peer-spill", peer_key.verifying_key());
        let proof_bytes = sign_cursor_proof(&peer_key, "peer-spill", 1, journal_tip);
        pool.register_peer_cursor_proof(SpillCursorProof {
            holder: "peer-spill".to_owned(),
            epoch: 1,
            replayed_position: journal_tip,
            proof: proof_bytes,
        })
        .map_err(|e| TestCaseError::fail(format!("register proof: {e}")))?;

        // Current eligibility contract: a spill peer must be observed at
        // the journal tip for READER_OBSERVATION_CYCLES consecutive renewal
        // cycles before select_successor will pick it.
        for cycle in 1..=10_u64 {
            let observed = pool.observe_spill_peer(
                "peer-spill",
                cycle,
                true,
                true,
                true,
                journal_tip,
                journal_tip,
                1,
            );
            prop_assert!(observed);
        }

        pool.set_overload_level(OverloadLevel::Warning);
        let decisions = pool.evaluate_scaling("raid", journal_tip, 1000, 1000);
        prop_assert!(decisions.iter().any(|d| matches!(
            d,
            ScaleDecision::SpillToPeer { app_id, target_host, .. }
            if app_id == "raid" && target_host == "peer-spill"
        )), "expected variant match");
    }
}
