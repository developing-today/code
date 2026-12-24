//! Cross-module property-based integration tests for `instance_pool`,
//! `instance_pool::lan_host`, and `instance_pool::scaling` (Refs #20785).

use std::collections::BTreeSet;
use std::str::FromStr;

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_worlds::instance_pool::{
    GraduationError, GraduationSnapshot, HostingShape, InstancePersistenceClass,
    InstancePoolConfig, InstancePoolOrchestrator, LanGameHostController, LanGameRegistration,
    LanHostError, LanHostRequest, verify_graduation_invariants,
};
use proptest::prelude::*;

fn arb_shape() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

proptest! {
    #[test]
    fn hosting_shape_parse_round_trip_and_obligations_preserve_world_id(
        shape in arb_shape(),
        bad_name in "unknown_shape_[a-z0-9]{1,12}",
    ) {
        let parsed = match HostingShape::from_str(shape.as_str()) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("as_str failed to parse: {err}"))),
        };
        prop_assert_eq!(parsed, shape);
        prop_assert!(HostingShape::from_str(&bad_name).is_err());

        let ob = shape.obligations();
        prop_assert_eq!(ob.shape, shape);
        prop_assert!(ob.preserves_world_id_on_graduation);
        prop_assert!(ob.allows_custom_encrypted_relay);
        let expected_multi = matches!(
            shape,
            HostingShape::CommunityHub | HostingShape::HostedBackstop
        );
        prop_assert_eq!(ob.supports_multi_instance_pool, expected_multi);
        prop_assert_eq!(
            ob.requires_central_hosted_custody,
            shape == HostingShape::HostedBackstop
        );
    }

    #[test]
    fn verify_graduation_invariants_accepts_shape_change_and_rejects_any_mutation(
        before_shape in arb_shape(),
        after_shape in arb_shape(),
        world_id in "[a-z0-9-]{4,20}",
        schema in "id\\.journal/v[1-9]",
        caps in prop::collection::btree_set("[a-z_]{3,12}", 0..5),
    ) {
        let before = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: before_shape,
        };
        let after_same = GraduationSnapshot {
            world_id: world_id.clone(),
            journal_schema: schema.clone(),
            capabilities: caps.clone(),
            shape: after_shape,
        };
        prop_assert!(verify_graduation_invariants(&before, &after_same).is_ok());

        let mut bad_world = after_same.clone();
        bad_world.world_id = format!("{world_id}-mut");
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &bad_world),
            Err(GraduationError::WorldIdChanged { .. })
        ), "expected Err");

        let mut bad_schema = after_same.clone();
        bad_schema.journal_schema = format!("{schema}-alt");
        prop_assert!(matches!(
            verify_graduation_invariants(&before, &bad_schema),
            Err(GraduationError::JournalSchemaChanged { .. })
        ), "expected Err");

        let mut bad_caps = after_same;
        bad_caps.capabilities.insert("extra_cap_drift".to_owned());
        prop_assert_eq!(
            verify_graduation_invariants(&before, &bad_caps),
            Err(GraduationError::CapabilitiesChanged)
        );
    }

    #[test]
    fn instance_pool_orchestrator_next_seq_is_monotonic_and_never_zero(
        updates in prop::collection::vec(0_u64..10_000, 1..20),
    ) {
        let mut pool = InstancePoolOrchestrator::new("node-local", InstancePoolConfig::default());
        let mut high_water = pool.next_instance_seq();
        prop_assert!(high_water >= 1);

        for seq in updates {
            pool.set_next_instance_seq(seq);
            let current = pool.next_instance_seq();
            prop_assert!(current >= 1);
            prop_assert!(current >= high_water);
            prop_assert!(current >= seq.max(1));
            high_water = current;
        }
    }

    #[test]
    fn lan_game_host_controller_rejects_unencrypted_relay_urls_fail_closed(
        seed in any::<[u8; 32]>(),
        host_label in "[a-z0-9]{3,12}",
        world_id in "[a-z0-9-]{4,16}",
        now_ms in 1_000_u64..1_000_000,
    ) {
        let mut controller = LanGameHostController::new("local-host", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&seed);
        let req = LanHostRequest {
            registration: LanGameRegistration {
                app_id: "chess".to_owned(),
                title: "Chess".to_owned(),
                max_players: 2,
                supports_spectators: true,
                default_persistence: InstancePersistenceClass::Ephemeral,
                requires_cross_world_write: false,
            },
            world_id,
            journal_schema: "id.journal/v1".to_owned(),
            capabilities: BTreeSet::new(),
            endpoint_ticket: "endpoint-ticket-placeholder".to_owned(),
            home_relay_urls: vec![format!("http://{host_label}.example.invalid/")],
            lan_addrs: Vec::new(),
            facts_hash: [7_u8; 32],
            hosting_shape: HostingShape::FriendTicket,
            persistence: None,
            ttl_ms: 60_000,
            initial_path: ConnectionPathKind::EncryptedRelay,
        };

        let result = controller.host_game_on_lan(req, &key, now_ms);
        prop_assert!(matches!(result, Err(LanHostError::InvalidRelayUrl(_))));
    }

    #[test]
    fn instance_pool_spill_peer_observation_and_registration_lookup(
        seed in any::<[u8; 32]>(),
        app_id in "[a-z][a-z0-9_-]{2,14}",
        max_players in 1_u32..64,
        journal_tip in 1_u64..50_000,
    ) {
        let mut pool = InstancePoolOrchestrator::new("local-node", InstancePoolConfig::default());
        let reg = LanGameRegistration {
            app_id: app_id.clone(),
            title: format!("App {app_id}"),
            max_players,
            supports_spectators: true,
            default_persistence: InstancePersistenceClass::Ephemeral,
            requires_cross_world_write: false,
        };
        pool.register_game(reg.clone());
        prop_assert_eq!(pool.registration(&app_id), Some(&reg));
        prop_assert_eq!(pool.local_node_id(), "local-node");

        let key = SigningKey::from_bytes(&seed);
        pool.configure_spill_peer("peer-alpha", key.verifying_key());
        prop_assert!(pool.observe_spill_peer(
            "peer-alpha",
            1,
            true,
            true,
            true,
            journal_tip,
            journal_tip,
            0,
        ));
        prop_assert!(!pool.observe_spill_peer(
            "peer-unconfigured",
            1,
            true,
            true,
            true,
            journal_tip,
            journal_tip,
            0,
        ));
    }
}
