//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Covers `Shape2Ticket` signing, verification, canonical URI and JSON
//! round-trips, saturating expiry boundaries, tamper and malformed-input
//! rejection, and `LanGameDirectory` capacity, signer-binding, staleness,
//! eviction, and fail-closed path-upgrade invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 10, seed.max(1))), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn make_payload(
    seed: u8,
    world_id: String,
    app_id: String,
    instance_id: String,
    issued_at_ms: u64,
    ttl_ms: u64,
    facts_hash: [u8; 32],
    path_status: ConnectionPathKind,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: sample_endpoint_ticket(seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "solo_lan".to_owned(),
        home_relay_urls: vec!["https://relay.example.org:3340".to_owned()],
        lan_addrs: vec![
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 10, seed.max(1))), 4433),
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 4434),
        ],
        facts_hash,
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #[test]
    fn lan_ticket_sign_verify_uri_json_and_expiry_boundaries(
        seed in 1u8..=250u8,
        world_id in "[a-z0-9_-]{1,18}",
        app_id in "[a-z0-9_-]{1,14}",
        instance_id in "[a-z0-9_-]{1,14}",
        issued_at_ms in 0u64..100_000u64,
        ttl_ms in 1u64..100_000u64,
        facts_hash in prop::array::uniform32(any::<u8>()),
        path_status in arb_path_kind()
    ) {
        let signing_key = SigningKey::from_bytes(&[seed; 32]);
        let payload = make_payload(
            seed,
            world_id,
            app_id,
            instance_id,
            issued_at_ms,
            ttl_ms,
            facts_hash,
            path_status,
        );
        let ticket = Shape2Ticket::sign(payload, &signing_key).unwrap();

        prop_assert!(ticket.canonical_signing_bytes().starts_with(SHAPE2_TICKET_DOMAIN));
        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(expires - 1));
        prop_assert!(ticket.is_expired(expires));
        prop_assert!(ticket.verify(Some(expires - 1)).is_ok());
        prop_assert_eq!(
            ticket.verify(Some(expires)).unwrap_err(),
            LanTicketError::Expired {
                now_ms: expires,
                expires_at_ms: expires,
            }
        );

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let from_uri = Shape2Ticket::from_uri(&uri, Some(expires - 1)).unwrap();
        prop_assert_eq!(&from_uri, &ticket);

        let json = serde_json::to_string(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);
    }

    #[test]
    fn lan_ticket_saturating_max_expiry_and_fail_closed_errors(
        seed in 1u8..=250u8,
        world_id in "[a-z0-9_-]{1,12}",
        app_id in "[a-z0-9_-]{1,12}",
        instance_id in "[a-z0-9_-]{1,12}",
        facts_hash in prop::array::uniform32(any::<u8>()),
        flip_idx in 0usize..64usize
    ) {
        let signing_key = SigningKey::from_bytes(&[seed; 32]);

        let max_payload = make_payload(
            seed,
            world_id.clone(),
            app_id.clone(),
            instance_id.clone(),
            u64::MAX - 10,
            100,
            facts_hash,
            ConnectionPathKind::LanDirect,
        );
        let max_ticket = Shape2Ticket::sign(max_payload, &signing_key).unwrap();
        prop_assert_eq!(max_ticket.expires_at_ms(), u64::MAX);
        prop_assert!(!max_ticket.is_expired(u64::MAX - 1));
        prop_assert!(max_ticket.is_expired(u64::MAX));

        let mut zero_ttl = make_payload(
            seed,
            world_id.clone(),
            app_id.clone(),
            instance_id.clone(),
            10,
            0,
            facts_hash,
            ConnectionPathKind::LanDirect,
        );
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl.clone(), &signing_key).unwrap_err(),
            LanTicketError::InvalidTtl
        );

        zero_ttl.ttl_ms = 500;
        zero_ttl.world_id = "   ".to_owned();
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl.clone(), &signing_key).unwrap_err(),
            LanTicketError::EmptyField { field: "world_id" }
        );

        zero_ttl.world_id = world_id;
        zero_ttl.home_relay_urls = vec!["http://insecure.example.org".to_owned()];
        prop_assert!(matches!(
            Shape2Ticket::sign(zero_ttl, &signing_key).unwrap_err(),
            LanTicketError::InvalidRelayUrl(_)
        ));

        let mut tampered = max_ticket.clone();
        tampered.signature[flip_idx] ^= 0x01;
        prop_assert_eq!(
            tampered.verify(None).unwrap_err(),
            LanTicketError::InvalidSignature
        );

        prop_assert_eq!(
            Shape2Ticket::from_uri("https://wrong.prefix/abc", None).unwrap_err(),
            LanTicketError::InvalidUriPrefix
        );
        let bad_uri = format!("{SHAPE2_TICKET_URI_PREFIX}%%%");
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&bad_uri, None).unwrap_err(),
            LanTicketError::DecodeError(_)
        ));
    }

    #[test]
    fn lan_directory_capacity_signer_staleness_and_path_upgrade(
        seed_a in 1u8..=120u8,
        seed_b in 121u8..=240u8,
        world_id in "[a-z0-9_-]{1,12}",
        app_id in "[a-z0-9_-]{1,12}",
        facts_hash in prop::array::uniform32(any::<u8>()),
        occupancy in 0u32..=16u32,
        max_players in 1u32..=32u32
    ) {
        let default_dir = LanGameDirectory::default();
        prop_assert_eq!(default_dir.max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);
        prop_assert!(default_dir.is_empty());

        let clamped = LanGameDirectory::new(0);
        prop_assert_eq!(clamped.max_entries(), 1);

        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);
        let mut dir = LanGameDirectory::new(2);

        let t1 = Shape2Ticket::sign(
            make_payload(
                seed_a,
                world_id.clone(),
                app_id.clone(),
                "inst-1".to_owned(),
                1000,
                5000,
                facts_hash,
                ConnectionPathKind::EncryptedRelay,
            ),
            &key_a,
        )
        .unwrap();
        dir.upsert_ticket(t1.clone(), "Game 1", occupancy, max_players, 1000)
            .unwrap();
        prop_assert_eq!(dir.len(), 1);
        prop_assert_eq!(dir.find_by_world(&world_id).len(), 1);
        prop_assert_eq!(dir.find_by_app(&app_id).len(), 1);

        let hijack = Shape2Ticket::sign(
            make_payload(
                seed_b,
                world_id.clone(),
                app_id.clone(),
                "inst-1".to_owned(),
                2000,
                5000,
                facts_hash,
                ConnectionPathKind::LanDirect,
            ),
            &key_b,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(hijack, "Hijack", 1, 4, 2000).unwrap_err(),
            LanTicketError::SignerMismatch {
                world_id: world_id.clone(),
                instance_id: "inst-1".to_owned(),
            }
        );

        let stale = Shape2Ticket::sign(
            make_payload(
                seed_a,
                world_id.clone(),
                app_id.clone(),
                "inst-1".to_owned(),
                900,
                5000,
                facts_hash,
                ConnectionPathKind::LanDirect,
            ),
            &key_a,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(stale, "Stale", 1, 4, 2000).unwrap_err(),
            LanTicketError::StaleTicket {
                issued_at_ms: 900,
                existing_issued_at_ms: 1000,
            }
        );

        let upgraded = dir.record_path_upgrade(
            &world_id,
            "inst-1",
            ConnectionPathKind::LanDirect,
            Some(4),
            Some("192.168.10.2:4433".to_owned()),
            2500,
        );
        prop_assert!(upgraded);
        let entry = dir.get(&world_id, "inst-1").unwrap();
        prop_assert_eq!(&entry.ticket, &t1);
        prop_assert_eq!(entry.observed_path, ConnectionPathKind::LanDirect);
        prop_assert_eq!(entry.last_seen_ms, 2500);

        let t2 = Shape2Ticket::sign(
            make_payload(
                seed_a,
                world_id.clone(),
                app_id.clone(),
                "inst-2".to_owned(),
                1500,
                5000,
                facts_hash,
                ConnectionPathKind::LanDirect,
            ),
            &key_a,
        )
        .unwrap();
        dir.upsert_ticket(t2, "Game 2", 1, 4, 3000).unwrap();

        let t3 = Shape2Ticket::sign(
            make_payload(
                seed_a,
                world_id.clone(),
                app_id,
                "inst-3".to_owned(),
                1600,
                5000,
                facts_hash,
                ConnectionPathKind::LanDirect,
            ),
            &key_a,
        )
        .unwrap();
        dir.upsert_ticket(t3, "Game 3", 1, 4, 3500).unwrap();
        prop_assert_eq!(dir.len(), 2);
        prop_assert!(dir.get(&world_id, "inst-1").is_none());
        prop_assert!(dir.get(&world_id, "inst-2").is_some());
        prop_assert!(dir.get(&world_id, "inst-3").is_some());

        let expired_upgrade = dir.record_path_upgrade(
            &world_id,
            "inst-2",
            ConnectionPathKind::EncryptedRelay,
            None,
            None,
            10_000,
        );
        prop_assert!(!expired_upgrade);
        prop_assert!(dir.get(&world_id, "inst-2").is_none());
        prop_assert_eq!(dir.evict_expired(10_000), 1);
        prop_assert!(dir.is_empty());
    }
}
