//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Covers `Shape2Ticket` signing, verification, canonical URI and JSON round-trips,
//! saturating `expires_at_ms` / `is_expired` boundaries, tamper rejection, and
//! `LanGameDirectory` capacity/eviction/lookup invariants.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, SHAPE2_TICKET_DOMAIN, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket,
    Shape2TicketPayload, endpoint_ticket_for_addr,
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
    #[test]
    fn shape2_ticket_sign_uri_json_roundtrip_and_expiry_boundary(
        seed in 1u8..=250,
        world_id in "[a-z0-9_-]{1,20}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        issued_at_ms in 1u64..100_000,
        ttl_ms in 1u64..100_000,
        facts_hash in prop::array::uniform32(any::<u8>())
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
        let ticket = Shape2Ticket::sign(payload, &key).expect("valid payload signs");
        prop_assert!(ticket.canonical_signing_bytes().starts_with(SHAPE2_TICKET_DOMAIN));

        let exp = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), exp);
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(!ticket.is_expired(exp - 1));
        prop_assert!(ticket.is_expired(exp));

        // Verify succeeds before expiry and fails at expiry.
        prop_assert!(ticket.verify(Some(exp - 1)).is_ok());
        prop_assert!(ticket.verify(Some(exp)).is_err());

        // URI round-trip preserves exact ticket.
        let uri = ticket.to_uri().expect("ticket encodes to URI");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let from_uri = Shape2Ticket::from_uri(&uri, Some(exp - 1)).expect("URI decodes");
        prop_assert_eq!(&from_uri, &ticket);

        // JSON round-trip preserves exact ticket.
        let json = serde_json::to_string(&ticket).expect("ticket serializes");
        let from_json: Shape2Ticket = serde_json::from_str(&json).expect("ticket deserializes");
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(exp - 1)).is_ok());

        // Tampering world_id or signature fails verification.
        let mut tampered_world = ticket.clone();
        tampered_world.world_id.push('x');
        prop_assert!(tampered_world.verify(None).is_err());

        let mut tampered_sig = ticket;
        tampered_sig.signature[0] ^= 0x01;
        prop_assert!(tampered_sig.verify(None).is_err());
    }

    #[test]
    fn lan_game_directory_enforces_capacity_and_evicts_expired(
        cap in 1usize..6,
        count in 1usize..10,
        base_ms in 1_000u64..10_000
    ) {
        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);
        prop_assert!(dir.is_empty());

        for idx in 0..count {
            let seed = 10 + (idx as u8);
            let key = SigningKey::from_bytes(&[seed; 32]);
            let payload = make_payload(
                seed,
                format!("world-{idx}"),
                "chess".to_owned(),
                format!("inst-{idx}"),
                base_ms,
                5_000,
                [seed; 32],
            );
            let ticket = Shape2Ticket::sign(payload, &key).expect("ticket signs");
            let _ = dir.upsert_ticket(
                ticket,
                format!("Match {idx}"),
                1,
                4,
                base_ms + (idx as u64),
            );
            prop_assert!(dir.len() <= cap);
        }

        let live_len = dir.len();
        prop_assert!(live_len <= cap);
        prop_assert_eq!(dir.list().len(), live_len);
        prop_assert_eq!(dir.find_by_app("chess").len(), live_len);

        // At base_ms + 5_000, every entry is expired and must be evicted.
        let evicted = dir.evict_expired(base_ms + 5_000);
        prop_assert_eq!(evicted, live_len);
        prop_assert!(dir.is_empty());
    }
}
