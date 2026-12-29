//! Property-based tests for `id_worlds::instance_pool::lan_host`.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::endpoint_ticket_for_addr;
use id_worlds::instance_pool::{
    GraduationError, HostedLanGame, HostingShape, InstancePersistenceClass, InstancePoolConfig,
    LanGameHostController, LanGameRegistration, LanHostError, LanHostRequest,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_slug() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

fn arb_hosting_shape() -> impl Strategy<Value = HostingShape> {
    prop_oneof![
        Just(HostingShape::SoloLan),
        Just(HostingShape::FriendTicket),
        Just(HostingShape::CommunityHub),
        Just(HostingShape::HostedBackstop),
    ]
}

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn arb_persistence() -> impl Strategy<Value = InstancePersistenceClass> {
    prop_oneof![
        Just(InstancePersistenceClass::Ephemeral),
        (1u64..=3600).prop_map(|secs| InstancePersistenceClass::AutoSaved {
            checkpoint_interval_secs: secs,
        }),
        Just(InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: "pin-1".to_owned(),
            lease_id: None
        }),
    ]
}

fn make_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_request(
    app_id: &str,
    world_id: String,
    journal_schema: String,
    seed: u8,
    port: u16,
    hosting_shape: HostingShape,
    persistence: InstancePersistenceClass,
    initial_path: ConnectionPathKind,
    ttl_ms: u64,
) -> LanHostRequest {
    let mut capabilities = BTreeSet::new();
    capabilities.insert("world.read".to_owned());
    LanHostRequest {
        registration: LanGameRegistration {
            app_id: app_id.to_owned(),
            title: format!("Game {app_id}"),
            max_players: 4,
            supports_spectators: true,
            default_persistence: persistence.clone(),
            requires_cross_world_write: false,
        },
        world_id,
        journal_schema,
        capabilities,
        endpoint_ticket: make_endpoint_ticket(seed, port),
        home_relay_urls: vec!["https://relay.example.invalid".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 77)),
            port,
        )],
        facts_hash: [seed; 32],
        hosting_shape,
        persistence: Some(persistence),
        ttl_ms,
        initial_path,
    }
}

proptest! {
    #[test]
    fn host_game_rejects_blank_world_id_atomically(
        app_id in arb_slug(),
        blank in "[ \\t\\r\\n]{0,6}",
        seed in any::<u8>(),
        port in 1024u16..=65000,
        shape in arb_hosting_shape(),
        persistence in arb_persistence(),
        path in arb_path_kind(),
        now_ms in 1_000u64..=1_000_000_000,
    ) {
        let mut ctrl = LanGameHostController::new("node-local", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed.wrapping_add(1); 32]);
        let req = make_request(
            &app_id,
            blank,
            "schema.v1".to_owned(),
            seed,
            port,
            shape,
            persistence,
            path,
            60_000,
        );
        let res = ctrl.host_game_on_lan(req, &key, now_ms);
        prop_assert_eq!(
            res,
            Err(LanHostError::Graduation(GraduationError::EmptyField {
                field: "world_id",
            }))
        );
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.pool().instances_for_app(&app_id).is_empty());
    }

    #[test]
    fn host_game_rejects_blank_journal_schema_atomically(
        app_id in arb_slug(),
        world_id in arb_slug(),
        blank in "[ \\t\\r\\n]{0,6}",
        seed in any::<u8>(),
        port in 1024u16..=65000,
        shape in arb_hosting_shape(),
        persistence in arb_persistence(),
        path in arb_path_kind(),
        now_ms in 1_000u64..=1_000_000_000,
    ) {
        let mut ctrl = LanGameHostController::new("node-local", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed.wrapping_add(2); 32]);
        let req = make_request(
            &app_id,
            world_id,
            blank,
            seed,
            port,
            shape,
            persistence,
            path,
            60_000,
        );
        let res = ctrl.host_game_on_lan(req, &key, now_ms);
        prop_assert_eq!(
            res,
            Err(LanHostError::Graduation(GraduationError::EmptyField {
                field: "journal_schema",
            }))
        );
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.pool().instances_for_app(&app_id).is_empty());
    }

    #[test]
    fn host_graduate_observe_and_json_roundtrip(
        app_id in arb_slug(),
        world_id in arb_slug(),
        schema in arb_slug(),
        seed in any::<u8>(),
        port in 1024u16..=65000,
        initial_shape in arb_hosting_shape(),
        target_shape in arb_hosting_shape(),
        persistence in arb_persistence(),
        initial_path in arb_path_kind(),
        next_path in arb_path_kind(),
        ttl_ms in 1_000u64..=3_600_000,
        now_ms in 1_000u64..=1_000_000_000,
        rtt_ms in prop::option::of(1u64..=500),
    ) {
        let mut ctrl = LanGameHostController::new("node-local", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed.wrapping_add(3); 32]);
        let req = make_request(
            &app_id,
            world_id.clone(),
            schema.clone(),
            seed,
            port,
            initial_shape,
            persistence.clone(),
            initial_path,
            ttl_ms,
        );

        let hosted = ctrl
            .host_game_on_lan(req, &key, now_ms)
            .map_err(|e| TestCaseError::fail(format!("host_game_on_lan failed: {e}")))?;

        let instance_id = hosted.instance.instance_id.clone();
        prop_assert_eq!(hosted.instance.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(hosted.instance.hosting_shape, initial_shape);
        prop_assert_eq!(hosted.instance.persistence.clone(), persistence.clone());
        prop_assert_eq!(hosted.graduation_snapshot.journal_schema.as_str(), schema.as_str());
        prop_assert!(ctrl.hosted_game(&instance_id).is_some());
        prop_assert_eq!(ctrl.hosted_games().len(), 1);

        let json = serde_json::to_string(&hosted)
            .map_err(|e| TestCaseError::fail(format!("serialize HostedLanGame failed: {e}")))?;
        let decoded: HostedLanGame = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize HostedLanGame failed: {e}")))?;
        prop_assert_eq!(decoded, hosted.clone());

        let graduated = ctrl
            .graduate_instance_shape(
                &instance_id,
                target_shape,
                vec!["https://relay-2.example.invalid".to_owned()],
                ttl_ms,
                &key,
                now_ms.saturating_add(10),
            )
            .map_err(|e| TestCaseError::fail(format!("graduate_instance_shape failed: {e}")))?;

        prop_assert_eq!(graduated.instance.instance_id.as_str(), instance_id.as_str());
        prop_assert_eq!(graduated.instance.world_id.as_str(), world_id.as_str());
        prop_assert_eq!(graduated.instance.persistence.clone(), persistence);
        prop_assert_eq!(graduated.instance.hosting_shape, target_shape);
        prop_assert_eq!(graduated.graduation_snapshot.journal_schema.as_str(), schema.as_str());

        let telemetry = ctrl
            .observe_instance_path(
                &instance_id,
                next_path,
                rtt_ms,
                Some("192.168.1.99:4433".to_owned()),
                now_ms.saturating_add(20),
            )
            .map_err(|e| TestCaseError::fail(format!("observe_instance_path failed: {e}")))?;
        prop_assert_eq!(telemetry.current_path, Some(next_path));

        let unknown_res = ctrl.observe_instance_path(
            "nonexistent-instance-id",
            next_path,
            None,
            None,
            now_ms.saturating_add(30),
        );
        prop_assert!(matches!(
            unknown_res,
            Err(LanHostError::HostedInstanceNotFound(_))
        ));

        let mut restored = LanGameHostController::new("node-local", InstancePoolConfig::default());
        restored
            .restore_hosted_game(graduated.clone())
            .map_err(|e| TestCaseError::fail(format!("restore_hosted_game failed: {e}")))?;
        prop_assert_eq!(restored.hosted_game(&instance_id), Some(&graduated));
    }
}
