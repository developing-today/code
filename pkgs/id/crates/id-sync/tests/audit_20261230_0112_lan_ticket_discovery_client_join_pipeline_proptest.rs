//! Property-based tests for `id-sync` Shape 2 LAN/P2P tickets, bounded LAN
//! discovery directory, client discovery settings, and join route selection
//! (`lan_ticket`, `discovery_client`, `discovery_join`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::announcement::Visibility;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{DIRECT_DISCLOSURE, JoinRoute, route_for};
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

fn arb_non_empty_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,15}"
}

fn make_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
        port.max(1),
    );
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    seed: u8,
    world_id: String,
    app_id: String,
    instance_id: String,
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    let port = 4000u16.saturating_add(u16::from(seed));
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(seed, port),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec![
            "https://relay.community.example:3340".to_owned(),
            "http://127.0.0.1:3340".to_owned(),
        ],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
            port,
        )],
        facts_hash: *blake3::hash(&[seed, 0xA5]).as_bytes(),
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn shape2_ticket_sign_verify_uri_json_roundtrip_and_expiry_boundaries(
        seed in 1u8..=250,
        world_id in arb_non_empty_id(),
        app_id in arb_non_empty_id(),
        instance_id in arb_non_empty_id(),
        path_status in arb_path_kind(),
        issued_at_ms in 0u64..1_000_000_000,
        ttl_ms in 1u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let payload = make_payload(
            seed,
            world_id,
            app_id,
            instance_id,
            path_status,
            issued_at_ms,
            ttl_ms,
        );
        let Ok(ticket) = Shape2Ticket::sign(payload, &key) else {
            return Err(TestCaseError::fail("valid payload must sign"));
        };

        // Canonical signing bytes start with domain tag and are deterministic.
        let bytes_a = ticket.canonical_signing_bytes();
        let bytes_b = ticket.canonical_signing_bytes();
        prop_assert_eq!(&bytes_a, &bytes_b);
        prop_assert!(bytes_a.starts_with(SHAPE2_TICKET_DOMAIN));

        // Expiry boundary: valid at expires_at_ms - 1, expired at expires_at_ms.
        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(expires - 1));
        prop_assert!(ticket.is_expired(expires));
        prop_assert!(ticket.verify(Some(expires - 1)).is_ok());
        prop_assert_eq!(
            ticket.verify(Some(expires)),
            Err(LanTicketError::Expired {
                now_ms: expires,
                expires_at_ms: expires,
            })
        );

        // URI round-trip.
        let Ok(uri) = ticket.to_uri() else {
            return Err(TestCaseError::fail("verified ticket must encode to URI"));
        };
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let Ok(from_uri) = Shape2Ticket::from_uri(&uri, Some(expires - 1)) else {
            return Err(TestCaseError::fail("encoded URI must decode and verify"));
        };
        prop_assert_eq!(&from_uri, &ticket);

        // Wrong URI prefix fails closed.
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://example.com/not-a-ticket", None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        // JSON round-trip preserves exact fields and signature.
        let Ok(json) = serde_json::to_string(&ticket) else {
            return Err(TestCaseError::fail("ticket must serialize to JSON"));
        };
        let Ok(from_json) = serde_json::from_str::<Shape2Ticket>(&json) else {
            return Err(TestCaseError::fail("ticket JSON must deserialize"));
        };
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(expires - 1)).is_ok());

        // Tampering with facts_hash invalidates signature fail-closed.
        let mut tampered = ticket;
        tampered.facts_hash[0] ^= 0xFF;
        prop_assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));
    }

    #[test]
    fn shape2_ticket_rejects_zero_ttl_empty_fields_and_saturates_max_expiry(
        seed in 1u8..=200,
        ttl_near_max in 1u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);

        // Zero TTL rejected.
        let zero_ttl = make_payload(
            seed,
            "w1".to_owned(),
            "app1".to_owned(),
            "inst1".to_owned(),
            ConnectionPathKind::LanDirect,
            1_000,
            0,
        );
        prop_assert_eq!(Shape2Ticket::sign(zero_ttl, &key), Err(LanTicketError::InvalidTtl));

        // Empty world_id rejected.
        let empty_world = make_payload(
            seed,
            "   ".to_owned(),
            "app1".to_owned(),
            "inst1".to_owned(),
            ConnectionPathKind::LanDirect,
            1_000,
            5_000,
        );
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );

        // Near u64::MAX saturates without overflow.
        let sat_payload = make_payload(
            seed,
            "w-sat".to_owned(),
            "app-sat".to_owned(),
            "inst-sat".to_owned(),
            ConnectionPathKind::EncryptedRelay,
            u64::MAX - 5,
            ttl_near_max.saturating_add(10),
        );
        let Ok(sat_ticket) = Shape2Ticket::sign(sat_payload, &key) else {
            return Err(TestCaseError::fail("saturating expiry ticket must sign"));
        };
        prop_assert_eq!(sat_ticket.expires_at_ms(), u64::MAX);
        prop_assert!(!sat_ticket.is_expired(u64::MAX - 1));
        prop_assert!(sat_ticket.is_expired(u64::MAX));
    }

    #[test]
    fn lan_directory_enforces_capacity_signer_staleness_expiry_and_path_upgrades(
        seed_a in 1u8..=100,
        seed_b in 101u8..=200,
        cap in 0usize..=4,
        base_now in 10_000u64..100_000,
    ) {
        prop_assert_eq!(DEFAULT_LAN_DIRECTORY_CAPACITY, 256);

        let mut dir = LanGameDirectory::new(cap);
        let expected_cap = cap.max(1);
        prop_assert_eq!(dir.max_entries(), expected_cap);
        prop_assert!(dir.is_empty());

        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);

        let Ok(t1) = Shape2Ticket::sign(
            make_payload(
                seed_a,
                "world-alpha".to_owned(),
                "game-a".to_owned(),
                "inst-1".to_owned(),
                ConnectionPathKind::EncryptedRelay,
                base_now,
                5_000,
            ),
            &key_a,
        ) else {
            return Err(TestCaseError::fail("t1 must sign"));
        };

        prop_assert!(dir.upsert_ticket(t1.clone(), "Alpha Room", 1, 8, base_now + 100).is_ok());
        prop_assert_eq!(dir.len(), 1);
        prop_assert_eq!(dir.find_by_world("world-alpha").len(), 1);
        prop_assert_eq!(dir.find_by_app("game-a").len(), 1);

        // Different signer for the same unexpired (world_id, instance_id) is refused.
        let Ok(t_hijack) = Shape2Ticket::sign(
            make_payload(
                seed_b,
                "world-alpha".to_owned(),
                "game-a".to_owned(),
                "inst-1".to_owned(),
                ConnectionPathKind::LanDirect,
                base_now + 200,
                5_000,
            ),
            &key_b,
        ) else {
            return Err(TestCaseError::fail("t_hijack must sign"));
        };
        prop_assert_eq!(
            dir.upsert_ticket(t_hijack, "Hijack", 1, 8, base_now + 200),
            Err(LanTicketError::SignerMismatch {
                world_id: "world-alpha".to_owned(),
                instance_id: "inst-1".to_owned(),
            })
        );

        // Older issued_at_ms from same signer is refused as stale.
        let Ok(t_stale) = Shape2Ticket::sign(
            make_payload(
                seed_a,
                "world-alpha".to_owned(),
                "game-a".to_owned(),
                "inst-1".to_owned(),
                ConnectionPathKind::EncryptedRelay,
                base_now - 1,
                5_000,
            ),
            &key_a,
        ) else {
            return Err(TestCaseError::fail("t_stale must sign"));
        };
        prop_assert_eq!(
            dir.upsert_ticket(t_stale, "Stale", 1, 8, base_now + 200),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: base_now - 1,
                existing_issued_at_ms: base_now,
            })
        );

        // Live path upgrade updates observed_path without mutating signed ticket.
        prop_assert!(dir.record_path_upgrade(
            "world-alpha",
            "inst-1",
            ConnectionPathKind::LanDirect,
            Some(3),
            Some("192.168.1.10:4433".to_owned()),
            base_now + 300,
        ));
        let Some(entry) = dir.get("world-alpha", "inst-1") else {
            return Err(TestCaseError::fail("entry must still exist after path upgrade"));
        };
        prop_assert_eq!(entry.observed_path, ConnectionPathKind::LanDirect);
        prop_assert_eq!(&entry.ticket, &t1);

        // Path upgrade on expired entry fails closed and evicts it.
        prop_assert!(!dir.record_path_upgrade(
            "world-alpha",
            "inst-1",
            ConnectionPathKind::WanDirectHolePunched,
            Some(12),
            None,
            base_now + 5_000,
        ));
        prop_assert!(dir.is_empty());

        // Inserting more distinct entries than capacity never exceeds max_entries.
        for idx in 0..(expected_cap + 2) {
            let Ok(tk) = Shape2Ticket::sign(
                make_payload(
                    seed_a,
                    format!("w-{idx}"),
                    "game-cap".to_owned(),
                    format!("i-{idx}"),
                    ConnectionPathKind::LanDirect,
                    base_now + 6_000,
                    10_000,
                ),
                &key_a,
            ) else {
                return Err(TestCaseError::fail("capacity test ticket must sign"));
            };
            // format! hoisted out of prop_assert!: the macro stringifies
            // its condition, so the {idx} capture inside would be read as
            // a prop_assert! format argument (same class as the vfs hoists).
            let room_name = format!("Room {idx}");
            prop_assert!(
                dir.upsert_ticket(tk, room_name, 0, 4, base_now + 6_000 + idx as u64)
                    .is_ok()
            );
            prop_assert!(dir.len() <= expected_cap);
        }
        prop_assert_eq!(dir.len(), expected_cap);
        prop_assert_eq!(dir.evict_expired(base_now + 20_000), expected_cap);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn discovery_client_config_and_join_route_invariants(
        keys in prop::collection::vec(prop::array::uniform32(any::<u8>()), 0..8),
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay_hint in proptest::option::of("https://relay-[a-z0-9]{1,8}\\.example:3340"),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host()
            .with_relay_required(relay_required)
            .with_facts_required(facts_required);

        prop_assert!(cfg.is_invite_only());
        prop_assert_eq!(cfg.subscription_count(), 0);
        prop_assert_eq!(cfg.allows_direct_connections(), direct_connections_allowed(relay_required));
        prop_assert_eq!(cfg.allows_direct_connections(), !relay_required);
        prop_assert_eq!(
            cfg.relay_disclosure(),
            if relay_required { Some(RELAY_REQUIRED_DISCLOSURE) } else { None }
        );
        prop_assert_eq!(cfg.facts_required, facts_required);

        // Subscribe preserves first-seen order and deduplicates.
        let mut expected_order: Vec<[u8; 32]> = Vec::new();
        for key in &keys {
            cfg.subscribe(*key);
            cfg.subscribe(*key);
            if !expected_order.contains(key) {
                expected_order.push(*key);
            }
            prop_assert!(cfg.is_subscribed(key));
        }
        prop_assert_eq!(&cfg.subscribed_registries, &expected_order);
        prop_assert_eq!(cfg.subscription_count(), expected_order.len());
        prop_assert_eq!(cfg.is_invite_only(), expected_order.is_empty());

        // Unsubscribing all keys returns to invite-only.
        for key in &expected_order {
            cfg.unsubscribe(key);
            prop_assert!(!cfg.is_subscribed(key));
        }
        prop_assert!(cfg.is_invite_only());

        // Visibility rules.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        // Join route selection enforces relay-required mode fail-closed.
        let route_res = route_for(&cfg, relay_hint.as_deref());
        match (relay_required, relay_hint) {
            (false, hint) => {
                let Ok(route) = route_res else {
                    return Err(TestCaseError::fail("direct-allowed route must succeed"));
                };
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: hint });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(hint)) => {
                let Ok(route) = route_res else {
                    return Err(TestCaseError::fail("relay-only route with hint must succeed"));
                };
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: hint });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(route_res.is_err());
            }
        }
    }
}
