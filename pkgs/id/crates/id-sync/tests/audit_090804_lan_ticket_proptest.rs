//! Property-based tests for `id_sync::lan_ticket` signing, URI/JSON round-trips,
//! saturating TTL expiry, tamper detection, and `LanGameDirectory` invariants.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    seed: u8,
    world_id: String,
    app_id: String,
    instance_id: String,
    issued_at_ms: u64,
    ttl_ms: u64,
    facts_hash: [u8; 32],
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: sample_endpoint_ticket(seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.community.example:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
            4433,
        )],
        facts_hash,
        path_status: ConnectionPathKind::EncryptedRelay,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn shape2_ticket_round_trips_and_enforces_expiry_and_tamper_resistance(
        seed in 1_u8..=250_u8,
        world_id in "[a-z0-9_-]{1,18}",
        app_id in "[a-z0-9_-]{1,14}",
        instance_id in "[a-z0-9_-]{1,14}",
        issued_at_ms in 1_u64..100_000_u64,
        ttl_ms in 1_u64..100_000_u64,
        facts_hash in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let payload = make_payload(
            seed,
            world_id,
            app_id,
            instance_id,
            issued_at_ms,
            ttl_ms,
            facts_hash,
        );

        let signed = Shape2Ticket::sign(payload, &key);
        prop_assert!(signed.is_ok());
        if let Ok(ticket) = signed {
            let expected_exp = issued_at_ms.saturating_add(ttl_ms);
            prop_assert_eq!(ticket.expires_at_ms(), expected_exp);
            prop_assert!(!ticket.is_expired(issued_at_ms));
            prop_assert!(!ticket.is_expired(expected_exp - 1));
            prop_assert!(ticket.is_expired(expected_exp));

            prop_assert!(ticket.verify(Some(issued_at_ms)).is_ok());
            prop_assert!(ticket.verify(Some(expected_exp)).is_err());

            // URI round-trip.
            let uri_res = ticket.to_uri();
            prop_assert!(uri_res.is_ok());
            if let Ok(uri) = uri_res {
                prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
                let parsed = Shape2Ticket::from_uri(&uri, Some(issued_at_ms));
                prop_assert_eq!(parsed.ok(), Some(ticket.clone()));
            }

            // JSON round-trip.
            let json_res = serde_json::to_vec(&ticket);
            prop_assert!(json_res.is_ok());
            if let Ok(bytes) = json_res {
                let decoded = serde_json::from_slice::<Shape2Ticket>(&bytes);
                prop_assert_eq!(decoded.ok(), Some(ticket.clone()));
            }

            // Tampering with signed metadata breaks verification.
            let mut tampered = ticket;
            tampered.ttl_ms = tampered.ttl_ms.wrapping_add(1);
            prop_assert!(tampered.verify(None).is_err());
        }
    }

    #[test]
    fn lan_game_directory_respects_capacity_and_evicts_expired_tickets(
        cap in 1_usize..=6_usize,
        count in 1_usize..=10_usize,
        seed in 1_u8..=200_u8,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);
        prop_assert!(dir.is_empty());

        for idx in 0..count {
            let payload = make_payload(
                seed,
                format!("world-{idx}"),
                "arcade".to_owned(),
                format!("inst-{idx}"),
                1_000,
                500,
                [seed; 32],
            );
            let signed = Shape2Ticket::sign(payload, &key);
            prop_assert!(signed.is_ok());
            if let Ok(ticket) = signed {
                let res = dir.upsert_ticket(ticket, format!("game-{idx}"), 1, 2, 1_100);
                prop_assert!(res.is_ok());
                prop_assert!(dir.len() <= cap);
            }
        }

        // All entries expire at 1_500; evicting at 1_500 clears the directory.
        let before = dir.len();
        let evicted = dir.evict_expired(1_500);
        prop_assert_eq!(evicted, before);
        prop_assert!(dir.is_empty());
    }
}
