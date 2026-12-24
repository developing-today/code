//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Covers `Shape2Ticket` signing, URI and JSON round-trips, saturating TTL
//! expiry boundaries, fail-closed field/URI/tamper rejection, and
//! `LanGameDirectory` capacity, signer-binding, staleness, eviction, and path
//! telemetry invariants.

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

fn path_kind_strategy() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn socket_addr_strategy() -> impl Strategy<Value = SocketAddr> {
    prop_oneof![
        (any::<[u8; 4]>(), 1024u16..=65535u16)
            .prop_map(|(ip, port)| SocketAddr::new(IpAddr::V4(Ipv4Addr::from(ip)), port)),
        (any::<[u8; 16]>(), 1024u16..=65535u16)
            .prop_map(|(ip, port)| SocketAddr::new(IpAddr::V6(Ipv6Addr::from(ip)), port)),
    ]
}

fn endpoint_ticket_from_seed(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

#[test]
fn protocol_constants_match_contract() {
    assert_eq!(
        SHAPE2_TICKET_DOMAIN,
        b"developing-today/id/shape2-lan-ticket/v1\0"
    );
    assert_eq!(SHAPE2_TICKET_URI_PREFIX, "id-ticket://v2/");
    assert_eq!(DEFAULT_LAN_DIRECTORY_CAPACITY, 256);
    assert_eq!(LanGameDirectory::new(0).max_entries(), 1);
}

proptest! {
    #[test]
    fn shape2_ticket_sign_uri_and_json_round_trip(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        port in 1024u16..=65535u16,
        world_id in "[a-z0-9_-]{1,24}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        hosting_shape in prop::sample::select(&["solo_lan", "friend_ticket", "community_hub", "hosted_backstop"][..]),
        lan_addrs in prop::collection::vec(socket_addr_strategy(), 0..=3),
        facts_hash in any::<[u8; 32]>(),
        path_status in path_kind_strategy(),
        issued_at_ms in 0u64..=(u64::MAX - 10_000),
        ttl_ms in 1u64..=10_000u64,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let payload = Shape2TicketPayload {
            endpoint_ticket: endpoint_ticket_from_seed(ep_seed, port),
            world_id,
            app_id,
            instance_id,
            hosting_shape: hosting_shape.to_owned(),
            home_relay_urls: vec!["https://relay.example.test:3340".to_owned()],
            lan_addrs,
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        };

        let ticket = Shape2Ticket::sign(payload, &signing_key).unwrap();
        let expires_at = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expires_at);
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires_at));

        // Verify succeeds strictly before expiry and fails at expiry.
        prop_assert!(ticket.verify(Some(issued_at_ms)).is_ok());
        prop_assert_eq!(
            ticket.verify(Some(expires_at)),
            Err(LanTicketError::Expired {
                now_ms: expires_at,
                expires_at_ms: expires_at,
            })
        );

        // Compact URI round-trip preserves full equality and verification.
        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let from_uri = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).unwrap();
        prop_assert_eq!(&from_uri, &ticket);

        // JSON round-trip preserves hex signature and verification.
        let json = serde_json::to_vec(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(issued_at_ms)).is_ok());
    }

    #[test]
    fn shape2_ticket_rejects_invalid_fields_and_uris(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        bad_uri in "[a-z0-9:/_-]{0,32}",
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let ep = endpoint_ticket_from_seed(ep_seed, 4433);

        // Zero TTL is rejected.
        let zero_ttl = Shape2TicketPayload {
            endpoint_ticket: ep.clone(),
            world_id: "world-1".to_owned(),
            app_id: "app-1".to_owned(),
            instance_id: "inst-1".to_owned(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: Vec::new(),
            lan_addrs: Vec::new(),
            facts_hash: [0u8; 32],
            path_status: ConnectionPathKind::LanDirect,
            issued_at_ms: 100,
            ttl_ms: 0,
        };
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl, &signing_key),
            Err(LanTicketError::InvalidTtl)
        );

        // Whitespace-only world_id is rejected.
        let empty_world = Shape2TicketPayload {
            endpoint_ticket: ep.clone(),
            world_id: "   ".to_owned(),
            app_id: "app-1".to_owned(),
            instance_id: "inst-1".to_owned(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: Vec::new(),
            lan_addrs: Vec::new(),
            facts_hash: [0u8; 32],
            path_status: ConnectionPathKind::LanDirect,
            issued_at_ms: 100,
            ttl_ms: 1000,
        };
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &signing_key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );

        // Unencrypted non-loopback HTTP relay URL is rejected.
        let bad_relay = Shape2TicketPayload {
            endpoint_ticket: ep,
            world_id: "world-1".to_owned(),
            app_id: "app-1".to_owned(),
            instance_id: "inst-1".to_owned(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: vec!["http://relay.public.example:3340".to_owned()],
            lan_addrs: Vec::new(),
            facts_hash: [0u8; 32],
            path_status: ConnectionPathKind::EncryptedRelay,
            issued_at_ms: 100,
            ttl_ms: 1000,
        };
        prop_assert!(matches!(
            Shape2Ticket::sign(bad_relay, &signing_key),
            Err(LanTicketError::InvalidRelayUrl(_))
        ));

        // Arbitrary URI without prefix is rejected fail-closed.
        if !bad_uri.trim().starts_with(SHAPE2_TICKET_URI_PREFIX) {
            prop_assert_eq!(
                Shape2Ticket::from_uri(&bad_uri, None),
                Err(LanTicketError::InvalidUriPrefix)
            );
        }
    }

    #[test]
    fn shape2_ticket_tamper_breaks_verification(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        sig_idx in 0usize..64usize,
        sig_bit in 0u8..8u8,
    ) {
        let signing_key = SigningKey::from_bytes(&key_seed);
        let ticket = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: endpoint_ticket_from_seed(ep_seed, 4433),
                world_id: "world-tamper".to_owned(),
                app_id: "chess".to_owned(),
                instance_id: "inst-0".to_owned(),
                hosting_shape: "friend_ticket".to_owned(),
                home_relay_urls: Vec::new(),
                lan_addrs: Vec::new(),
                facts_hash: [7u8; 32],
                path_status: ConnectionPathKind::LanDirect,
                issued_at_ms: 1_000,
                ttl_ms: 60_000,
            },
            &signing_key,
        )
        .unwrap();

        let mut bad_sig = ticket.clone();
        bad_sig.signature[sig_idx] ^= 1u8 << sig_bit;
        prop_assert_eq!(bad_sig.verify(None), Err(LanTicketError::InvalidSignature));

        let mut bad_world = ticket.clone();
        bad_world.world_id.push('z');
        prop_assert_eq!(bad_world.verify(None), Err(LanTicketError::InvalidSignature));

        let mut bad_facts = ticket;
        bad_facts.facts_hash[0] ^= 0xff;
        prop_assert_eq!(bad_facts.verify(None), Err(LanTicketError::InvalidSignature));
    }

    #[test]
    fn lan_game_directory_enforces_capacity_signer_binding_and_eviction(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        cap in 1usize..=6usize,
        total_items in 1usize..=12usize,
    ) {
        prop_assume!(seed_a != seed_b);
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);
        let ep = endpoint_ticket_from_seed(ep_seed, 4433);

        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);
        prop_assert!(dir.is_empty());

        for i in 0..total_items {
            let now_ms = 1_000 + u64::try_from(i).unwrap() * 10;
            let ticket = Shape2Ticket::sign(
                Shape2TicketPayload {
                    endpoint_ticket: ep.clone(),
                    world_id: "world-cap".to_owned(),
                    app_id: "arcade".to_owned(),
                    instance_id: format!("inst-{i}"),
                    hosting_shape: "solo_lan".to_owned(),
                    home_relay_urls: Vec::new(),
                    lan_addrs: Vec::new(),
                    facts_hash: [1u8; 32],
                    path_status: ConnectionPathKind::EncryptedRelay,
                    issued_at_ms: now_ms,
                    ttl_ms: 10_000,
                },
                &key_a,
            )
            .unwrap();
            dir.upsert_ticket(ticket, format!("Game {i}"), 1, 4, now_ms)
                .unwrap();
            prop_assert!(dir.len() <= cap);
        }

        // The most recent entry is always retained; a different signer cannot overwrite it.
        let latest_id = format!("inst-{}", total_items - 1);
        let latest_time = 1_000 + u64::try_from(total_items - 1).unwrap() * 10;
        let hijack = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: ep.clone(),
                world_id: "world-cap".to_owned(),
                app_id: "arcade".to_owned(),
                instance_id: latest_id.clone(),
                hosting_shape: "solo_lan".to_owned(),
                home_relay_urls: Vec::new(),
                lan_addrs: Vec::new(),
                facts_hash: [1u8; 32],
                path_status: ConnectionPathKind::LanDirect,
                issued_at_ms: latest_time + 1,
                ttl_ms: 10_000,
            },
            &key_b,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(hijack, "Hijack", 1, 4, latest_time + 1),
            Err(LanTicketError::SignerMismatch {
                world_id: "world-cap".to_owned(),
                instance_id: latest_id.clone(),
            })
        );

        // Stale issued_at_ms from the same signer is rejected.
        let stale = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: ep,
                world_id: "world-cap".to_owned(),
                app_id: "arcade".to_owned(),
                instance_id: latest_id.clone(),
                hosting_shape: "solo_lan".to_owned(),
                home_relay_urls: Vec::new(),
                lan_addrs: Vec::new(),
                facts_hash: [1u8; 32],
                path_status: ConnectionPathKind::LanDirect,
                issued_at_ms: latest_time - 1,
                ttl_ms: 10_000,
            },
            &key_a,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(stale, "Stale", 1, 4, latest_time + 1),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: latest_time - 1,
                existing_issued_at_ms: latest_time,
            })
        );

        // Path upgrade updates observed_path without mutating the signed ticket.
        let before_ticket = dir.get("world-cap", &latest_id).unwrap().ticket.clone();
        prop_assert!(dir.record_path_upgrade(
            "world-cap",
            &latest_id,
            ConnectionPathKind::LanDirect,
            Some(2),
            None,
            latest_time + 2,
        ));
        let upgraded = dir.get("world-cap", &latest_id).unwrap();
        prop_assert_eq!(upgraded.observed_path, ConnectionPathKind::LanDirect);
        prop_assert_eq!(&upgraded.ticket, &before_ticket);

        // Evicting well past all TTLs empties the directory.
        let evicted = dir.evict_expired(latest_time + 20_000);
        prop_assert!(evicted > 0);
        prop_assert!(dir.is_empty());
    }
}
