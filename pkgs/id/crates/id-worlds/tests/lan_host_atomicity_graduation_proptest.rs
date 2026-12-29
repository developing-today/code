//! Property-based tests for `instance_pool::lan_host` atomicity, relay URL
//! validation, hosting-shape graduation invariance, path telemetry upgrades,
//! and restore/JSON round-trips.
//!
//! Refs #20785.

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

fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn hosting_shape_strategy() -> impl Strategy<Value = HostingShape> {
    prop::sample::select(vec![
        HostingShape::SoloLan,
        HostingShape::FriendTicket,
        HostingShape::CommunityHub,
        HostingShape::HostedBackstop,
    ])
}

fn path_kind_strategy() -> impl Strategy<Value = ConnectionPathKind> {
    prop::sample::select(vec![
        ConnectionPathKind::LanDirect,
        ConnectionPathKind::WanDirectHolePunched,
        ConnectionPathKind::EncryptedRelay,
    ])
}

fn make_valid_request(
    app_id: &str,
    world_id: &str,
    seed: u8,
    shape: HostingShape,
    initial_path: ConnectionPathKind,
    ttl_ms: u64,
    caps: BTreeSet<String>,
) -> LanHostRequest {
    LanHostRequest {
        registration: sample_registration(app_id, 4),
        world_id: world_id.to_owned(),
        journal_schema: "id.journal/v1".to_owned(),
        capabilities: caps,
        endpoint_ticket: sample_endpoint_ticket(seed, 4433),
        home_relay_urls: vec!["https://relay.lan-club.example:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed)),
            4433,
        )],
        facts_hash: [seed; 32],
        hosting_shape: shape,
        persistence: Some(InstancePersistenceClass::PinnedPermanent {
            gc_pin_id: format!("pin-{world_id}"),
            lease_id: None,
        }),
        ttl_ms,
        initial_path,
    }
}

proptest! {
    #[test]
    fn blank_world_or_schema_is_rejected_atomically(
        blank_world in any::<bool>(),
        whitespace_len in 0_usize..=6_usize,
        seed in 1_u8..=250_u8,
    ) {
        let mut ctrl = LanGameHostController::new("node-alpha", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed; 32]);
        let blank = " ".repeat(whitespace_len);
        let mut req = make_valid_request(
            "chess",
            "world-1",
            seed,
            HostingShape::SoloLan,
            ConnectionPathKind::EncryptedRelay,
            60_000,
            BTreeSet::new(),
        );
        if blank_world {
            req.world_id = blank;
        } else {
            req.journal_schema = blank;
        }

        let res = ctrl.host_game_on_lan(req, &key, 10_000);
        match res {
            Err(LanHostError::Graduation(GraduationError::EmptyField { field })) => {
                if blank_world {
                    prop_assert_eq!(field, "world_id");
                } else {
                    prop_assert_eq!(field, "journal_schema");
                }
            }
            other => {
                prop_assert!(false, "expected EmptyField error, got {:?}", other);
            }
        }
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.directory().is_empty());
    }

    #[test]
    fn plaintext_http_relay_url_fails_closed_atomically(
        host_suffix in "[a-z0-9]{1,8}",
        seed in 1_u8..=250_u8,
    ) {
        let mut ctrl = LanGameHostController::new("node-beta", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed; 32]);
        let mut req = make_valid_request(
            "roguelike",
            "world-relay-check",
            seed,
            HostingShape::FriendTicket,
            ConnectionPathKind::EncryptedRelay,
            60_000,
            BTreeSet::new(),
        );
        req.home_relay_urls = vec![format!("http://relay-{host_suffix}.example:3340")];

        let res = ctrl.host_game_on_lan(req, &key, 20_000);
        prop_assert!(matches!(res, Err(LanHostError::InvalidRelayUrl(_))));
        prop_assert!(ctrl.hosted_games().is_empty());
        prop_assert!(ctrl.directory().is_empty());
    }

    #[test]
    fn host_graduate_and_observe_preserve_world_invariants_and_roundtrip_json(
        seed in 1_u8..=250_u8,
        initial_shape in hosting_shape_strategy(),
        target_shape in hosting_shape_strategy(),
        initial_path in path_kind_strategy(),
        upgraded_path in path_kind_strategy(),
        ttl_ms in 1_000_u64..=300_000_u64,
        rtt_ms in prop::option::of(1_u64..=500_u64),
        caps in prop::collection::btree_set("[a-z]{3,8}", 0..4),
    ) {
        let mut ctrl = LanGameHostController::new("node-gamma", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[seed; 32]);
        let world_id = format!("world-{seed}");
        let req = make_valid_request(
            "kanban",
            &world_id,
            seed,
            initial_shape,
            initial_path,
            ttl_ms,
            caps.clone(),
        );

        let Ok(hosted) = ctrl.host_game_on_lan(req, &key, 10_000) else {
            prop_assert!(false, "valid host_game_on_lan request should succeed");
            return Ok(());
        };
        let instance_id = hosted.instance.instance_id.clone();
        prop_assert_eq!(&hosted.instance.world_id, &world_id);
        prop_assert_eq!(hosted.graduation_snapshot.shape, initial_shape);
        prop_assert_eq!(&hosted.graduation_snapshot.capabilities, &caps);
        prop_assert!(hosted.ticket_uri.starts_with("id-ticket://v2/"));
        prop_assert!(hosted.ticket.verify(Some(10_500)).is_ok());

        // Path telemetry observation succeeds and updates hosted telemetry.
        let Ok(snap) = ctrl.observe_instance_path(
            &instance_id,
            upgraded_path,
            rtt_ms,
            Some("192.168.1.99:4433".to_owned()),
            11_000,
        ) else {
            prop_assert!(false, "observe_instance_path should succeed");
            return Ok(());
        };
        prop_assert_eq!(snap.current_path, Some(upgraded_path));

        // Zero-downtime graduation preserves world_id, journal_schema, and capabilities.
        let Ok(graduated) = ctrl.graduate_instance_shape(
            &instance_id,
            target_shape,
            vec!["https://relay-grad.lan-club.example:3340".to_owned()],
            ttl_ms,
            &key,
            12_000,
        ) else {
            prop_assert!(false, "graduate_instance_shape should succeed");
            return Ok(());
        };
        prop_assert_eq!(&graduated.instance.world_id, &world_id);
        prop_assert_eq!(&graduated.graduation_snapshot.world_id, &world_id);
        prop_assert_eq!(&graduated.graduation_snapshot.journal_schema, "id.journal/v1");
        prop_assert_eq!(&graduated.graduation_snapshot.capabilities, &caps);
        prop_assert_eq!(graduated.graduation_snapshot.shape, target_shape);
        prop_assert_eq!(graduated.ticket.hosting_shape.as_str(), target_shape.as_str());
        prop_assert!(graduated.ticket.verify(Some(12_500)).is_ok());

        // JSON round-trip and restore into a fresh controller preserve the record.
        let Ok(json) = serde_json::to_string(&graduated) else {
            prop_assert!(false, "HostedLanGame serialization failed");
            return Ok(());
        };
        let Ok(roundtripped) = serde_json::from_str::<HostedLanGame>(&json) else {
            prop_assert!(false, "HostedLanGame deserialization failed");
            return Ok(());
        };
        prop_assert_eq!(&roundtripped, &graduated);

        let mut restored_ctrl =
            LanGameHostController::new("node-gamma", InstancePoolConfig::default());
        let Ok(()) = restored_ctrl.restore_hosted_game(roundtripped.clone()) else {
            prop_assert!(false, "restore_hosted_game failed");
            return Ok(());
        };
        prop_assert_eq!(restored_ctrl.hosted_game(&instance_id), Some(&roundtripped));
    }

    #[test]
    fn unknown_instance_graduate_and_observe_return_not_found(
        missing_id in "missing-[a-z0-9]{1,10}",
        target_shape in hosting_shape_strategy(),
        path_kind in path_kind_strategy(),
    ) {
        let mut ctrl = LanGameHostController::new("node-delta", InstancePoolConfig::default());
        let key = SigningKey::from_bytes(&[7_u8; 32]);

        let grad_err = ctrl.graduate_instance_shape(
            &missing_id,
            target_shape,
            vec!["https://relay.lan-club.example:3340".to_owned()],
            60_000,
            &key,
            15_000,
        );
        prop_assert_eq!(grad_err, Err(LanHostError::HostedInstanceNotFound(missing_id.clone())));

        let obs_err = ctrl.observe_instance_path(&missing_id, path_kind, Some(10), None, 15_000);
        prop_assert_eq!(obs_err, Err(LanHostError::HostedInstanceNotFound(missing_id)));
    }
}
