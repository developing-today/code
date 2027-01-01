//! Property-based tests for `id_sync::lan_ticket` (Crate Audit 1A, run 20261228-061243).
//!
//! Covers `Shape2Ticket` Ed25519 signing/verification, URI and JSON round-trips,
//! saturating TTL boundary math, tamper/wrong-signer/empty-field/bad-relay-URL
//! fail-closed rejection, and `LanGameDirectory` capacity clamping, TTL eviction,
//! signer pinning, stale-ticket rejection, and live path-upgrade telemetry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn arb_id_token() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,15}"
}

fn arb_valid_relay_url() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9]{1,10}".prop_map(|h| format!("https://{h}.relay.example:3340")),
        (1024u16..=65535u16).prop_map(|p| format!("http://127.0.0.1:{p}")),
    ]
}

fn arb_lan_addr() -> impl Strategy<Value = SocketAddr> {
    (1u8..=254u8, 1024u16..=65535u16).prop_map(|(host, port)| {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, host)), port)
    })
}

fn make_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    ep_seed: u8,
    world_id: String,
    app_id: String,
    instance_id: String,
    hosting_shape: String,
    home_relay_urls: Vec<String>,
    lan_addrs: Vec<SocketAddr>,
    facts_hash: [u8; 32],
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(ep_seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape,
        home_relay_urls,
        lan_addrs,
        facts_hash,
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn shape2_ticket_sign_verify_uri_and_json_roundtrip(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<u8>(),
        world_id in arb_id_token(),
        app_id in arb_id_token(),
        instance_id in arb_id_token(),
        hosting_shape in arb_id_token(),
        relays in prop::collection::vec(arb_valid_relay_url(), 0..=3),
        lan_addrs in prop::collection::vec(arb_lan_addr(), 0..=3),
        facts_hash in any::<[u8; 32]>(),
        path_status in arb_path_kind(),
        issued_at_ms in 0u64..=10_000_000_000u64,
        ttl_ms in 1u64..=86_400_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload = make_payload(
            ep_seed,
            world_id,
            app_id,
            instance_id,
            hosting_shape,
            relays,
            lan_addrs,
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).expect("sign valid payload");

        let expected_expiry = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expected_expiry);
        prop_assert!(ticket.is_expired(expected_expiry));
        prop_assert!(!ticket.is_expired(expected_expiry - 1));

        let canonical = ticket.canonical_signing_bytes();
        prop_assert!(canonical.starts_with(SHAPE2_TICKET_DOMAIN));
        prop_assert_eq!(&canonical, &ticket.canonical_signing_bytes());

        let parsed_ep = ticket.verify(Some(expected_expiry - 1)).expect("verify live");
        prop_assert_eq!(parsed_ep.to_string(), ticket.endpoint_ticket.clone());

        let uri = ticket.to_uri().expect("encode uri");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let from_uri = Shape2Ticket::from_uri(&uri, Some(expected_expiry - 1)).expect("decode uri");
        prop_assert_eq!(&from_uri, &ticket);

        let json = serde_json::to_string(&ticket).expect("serialize json");
        let from_json: Shape2Ticket = serde_json::from_str(&json).expect("deserialize json");
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(None).is_ok());
    }

    #[test]
    fn shape2_ticket_ttl_saturation_and_expiry_boundaries(
        key_seed in any::<[u8; 32]>(),
        issued_at_ms in (u64::MAX - 10_000)..=u64::MAX,
        ttl_ms in 1u64..=50_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload = make_payload(
            3,
            "world-sat".to_owned(),
            "app-sat".to_owned(),
            "inst-sat".to_owned(),
            "lan".to_owned(),
            vec![],
            vec![],
            [0xAA; 32],
            ConnectionPathKind::LanDirect,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).expect("sign near u64::MAX");
        let exp = ticket.expires_at_ms();
        prop_assert_eq!(exp, issued_at_ms.saturating_add(ttl_ms));
        prop_assert_eq!(
            ticket.verify(Some(exp)),
            Err(LanTicketError::Expired {
                now_ms: exp,
                expires_at_ms: exp,
            })
        );
        if exp > 0 {
            prop_assert!(ticket.verify(Some(exp - 1)).is_ok());
        }

        let zero_ttl = make_payload(
            3,
            "world-zero".to_owned(),
            "app-zero".to_owned(),
            "inst-zero".to_owned(),
            "lan".to_owned(),
            vec![],
            vec![],
            [0u8; 32],
            ConnectionPathKind::LanDirect,
            1_000,
            0,
        );
        prop_assert_eq!(Shape2Ticket::sign(zero_ttl, &key), Err(LanTicketError::InvalidTtl));
    }

    #[test]
    fn shape2_ticket_rejects_tampering_wrong_signer_and_malformed_inputs(
        key_seed_a in any::<[u8; 32]>(),
        key_seed_b in any::<[u8; 32]>(),
        flip_idx in 0usize..32usize,
        flip_mask in 1u8..=u8::MAX,
        bad_suffix in "[a-z0-9]{1,12}",
    ) {
        let key_a = SigningKey::from_bytes(&key_seed_a);
        let key_b = SigningKey::from_bytes(&key_seed_b);
        let payload = make_payload(
            9,
            "world-tamper".to_owned(),
            "chess".to_owned(),
            "inst-1".to_owned(),
            "friend_ticket".to_owned(),
            vec!["https://relay.example:3340".to_owned()],
            vec![],
            [0x55; 32],
            ConnectionPathKind::EncryptedRelay,
            5_000,
            30_000,
        );
        let ticket = Shape2Ticket::sign(payload, &key_a).expect("sign");

        let mut tampered_hash = ticket.clone();
        tampered_hash.facts_hash[flip_idx] ^= flip_mask;
        prop_assert_eq!(tampered_hash.verify(None), Err(LanTicketError::InvalidSignature));

        let mut tampered_world = ticket.clone();
        tampered_world.world_id.push('x');
        prop_assert_eq!(tampered_world.verify(None), Err(LanTicketError::InvalidSignature));

        if key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes() {
            let mut wrong_signer = ticket;
            wrong_signer.signer_key = key_b.verifying_key().to_bytes();
            prop_assert_eq!(wrong_signer.verify(None), Err(LanTicketError::InvalidSignature));
        }

        let bad_prefix_uri = format!("https://example.invalid/{bad_suffix}");
        prop_assert_eq!(
            Shape2Ticket::from_uri(&bad_prefix_uri, None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        let bad_payload_uri = format!("{SHAPE2_TICKET_URI_PREFIX}!!!{bad_suffix}!!!");
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&bad_payload_uri, None),
            Err(LanTicketError::DecodeError(_))
        ), "expected None");

        let empty_world = make_payload(
            9,
            "   ".to_owned(),
            "chess".to_owned(),
            "inst-1".to_owned(),
            "lan".to_owned(),
            vec![],
            vec![],
            [0u8; 32],
            ConnectionPathKind::LanDirect,
            1_000,
            10_000,
        );
        prop_assert!(matches!(
            Shape2Ticket::sign(empty_world, &key_a),
            Err(LanTicketError::EmptyField { field: "world_id" })
        ), "expected Err(LanTicketError::EmptyField)");

        let insecure_relay = make_payload(
            9,
            "world-a".to_owned(),
            "chess".to_owned(),
            "inst-1".to_owned(),
            "lan".to_owned(),
            vec!["http://public.relay.example:3340".to_owned()],
            vec![],
            [0u8; 32],
            ConnectionPathKind::EncryptedRelay,
            1_000,
            10_000,
        );
        prop_assert!(matches!(
            Shape2Ticket::sign(insecure_relay, &key_a),
            Err(LanTicketError::InvalidRelayUrl(_))
        ), "expected Err(LanTicketError::InvalidRelayUrl)");
    }

    #[test]
    fn lan_game_directory_capacity_eviction_and_query_invariants(
        cap in 0usize..=6usize,
        count in 1usize..=12usize,
        key_seed in any::<[u8; 32]>(),
    ) {
        prop_assert_eq!(LanGameDirectory::default().max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);
        let mut dir = LanGameDirectory::new(cap);
        let effective_cap = cap.max(1);
        prop_assert_eq!(dir.max_entries(), effective_cap);
        prop_assert!(dir.is_empty());

        let key = SigningKey::from_bytes(&key_seed);
        for idx in 0..count {
            let now = 1_000u64 + u64::try_from(idx).unwrap() * 10;
            let payload = make_payload(
                u8::try_from(idx % 250).unwrap(),
                format!("world-{}", idx % 2),
                format!("app-{}", idx % 3),
                format!("inst-{idx}"),
                "lan".to_owned(),
                vec![],
                vec![],
                [u8::try_from(idx % 250).unwrap(); 32],
                ConnectionPathKind::LanDirect,
                now,
                5_000,
            );
            let ticket = Shape2Ticket::sign(payload, &key).expect("sign");
            dir.upsert_ticket(ticket, format!("Game {idx}"), 1, 4, now)
                .expect("upsert");
            prop_assert!(dir.len() <= effective_cap);
        }

        let expected_len = count.min(effective_cap);
        prop_assert_eq!(dir.len(), expected_len);
        prop_assert_eq!(dir.list().len(), expected_len);

        let w0 = dir.find_by_world("world-0").len();
        let w1 = dir.find_by_world("world-1").len();
        prop_assert_eq!(w0 + w1, expected_len);

        let evicted = dir.evict_expired(100_000);
        prop_assert_eq!(evicted, expected_len);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn lan_game_directory_signer_pinning_stale_rejection_and_path_upgrade(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        t0 in 1_000u64..=100_000u64,
        ttl in 1_000u64..=50_000u64,
        upgrade_path in arb_path_kind(),
        rtt_ms in prop::option::of(1u64..=500u64),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let mut dir = LanGameDirectory::new(8);

        let p1 = make_payload(
            1,
            "w-pin".to_owned(),
            "chess".to_owned(),
            "i-pin".to_owned(),
            "lan".to_owned(),
            vec![],
            vec![],
            [1u8; 32],
            ConnectionPathKind::EncryptedRelay,
            t0 + 100,
            ttl,
        );
        let t1 = Shape2Ticket::sign(p1, &key_a).expect("sign t1");
        dir.upsert_ticket(t1.clone(), "Title", 2, 4, t0 + 100).expect("upsert t1");

        // Stale issued_at_ms from the same signer is rejected.
        let p_stale = make_payload(
            1,
            "w-pin".to_owned(),
            "chess".to_owned(),
            "i-pin".to_owned(),
            "lan".to_owned(),
            vec![],
            vec![],
            [2u8; 32],
            ConnectionPathKind::LanDirect,
            t0 + 50,
            ttl,
        );
        let t_stale = Shape2Ticket::sign(p_stale, &key_a).expect("sign stale");
        prop_assert_eq!(
            dir.upsert_ticket(t_stale, "Stale", 2, 4, t0 + 110),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: t0 + 50,
                existing_issued_at_ms: t0 + 100,
            })
        );

        // Different signer for same (world_id, instance_id) is rejected.
        if key_a.verifying_key().to_bytes() != key_b.verifying_key().to_bytes() {
            let p_hijack = make_payload(
                2,
                "w-pin".to_owned(),
                "chess".to_owned(),
                "i-pin".to_owned(),
                "lan".to_owned(),
                vec![],
                vec![],
                [3u8; 32],
                ConnectionPathKind::LanDirect,
                t0 + 200,
                ttl,
            );
            let t_hijack = Shape2Ticket::sign(p_hijack, &key_b).expect("sign hijack");
            prop_assert_eq!(
                dir.upsert_ticket(t_hijack, "Hijack", 1, 4, t0 + 200),
                Err(LanTicketError::SignerMismatch {
                    world_id: "w-pin".to_owned(),
                    instance_id: "i-pin".to_owned(),
                })
            );
        }

        // Live path upgrade updates telemetry/observed_path without mutating signed ticket.
        let live_now = t0 + 150;
        prop_assert!(dir.record_path_upgrade(
            "w-pin",
            "i-pin",
            upgrade_path,
            rtt_ms,
            Some("192.168.1.50:4433".to_owned()),
            live_now,
        ));
        let entry = dir.get("w-pin", "i-pin").expect("entry still present");
        prop_assert_eq!(entry.observed_path, upgrade_path);
        prop_assert_eq!(entry.last_seen_ms, live_now);
        prop_assert_eq!(&entry.ticket, &t1);

        // Path upgrade at/after expiry evicts entry fail-closed and returns false.
        let exp_now = t1.expires_at_ms();
        prop_assert!(!dir.record_path_upgrade(
            "w-pin",
            "i-pin",
            ConnectionPathKind::LanDirect,
            Some(2),
            None,
            exp_now,
        ));
        prop_assert!(dir.get("w-pin", "i-pin").is_none());
    }
}
