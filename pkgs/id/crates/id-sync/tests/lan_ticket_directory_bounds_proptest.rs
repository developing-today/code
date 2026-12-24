//! Property-based tests for `lan_ticket::{Shape2Ticket, LanGameDirectory}`:
//! signing/URI round-trips, saturating expiry boundaries, signature tamper
//! refusal, capacity clamping, and stale/cross-signer rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn make_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn path_from_idx(idx: u8) -> ConnectionPathKind {
    match idx % 3 {
        0 => ConnectionPathKind::LanDirect,
        1 => ConnectionPathKind::WanDirectHolePunched,
        _ => ConnectionPathKind::EncryptedRelay,
    }
}

fn build_payload(
    seed: u8,
    world_suffix: u16,
    inst_suffix: u16,
    port: u16,
    issued_at_ms: u64,
    ttl_ms: u64,
    path_idx: u8,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(seed, port),
        world_id: format!("world-{world_suffix}"),
        app_id: "arcade".to_owned(),
        instance_id: format!("inst-{inst_suffix}"),
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.example.org:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
            port,
        )],
        facts_hash: *blake3::hash(&[seed, (world_suffix & 0xFF) as u8]).as_bytes(),
        path_status: path_from_idx(path_idx),
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// Signing a valid `Shape2TicketPayload` round-trips cleanly through
    /// `to_uri` / `from_uri` and JSON, saturates `expires_at_ms` on overflow,
    /// rejects expired verification timestamps, and rejects any tampered field.
    #[test]
    fn shape2_ticket_uri_round_trip_expiry_and_tamper_refusal(
        seed in 1u8..=200,
        world_suffix in 1u16..1_000,
        inst_suffix in 1u16..1_000,
        port in 1024u16..60_000,
        issued_at_ms in 1_000u64..1_000_000,
        ttl_ms in 1u64..1_000_000,
        path_idx in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let payload = build_payload(
            seed,
            world_suffix,
            inst_suffix,
            port,
            issued_at_ms,
            ttl_ms,
            path_idx,
        );
        let ticket = Shape2Ticket::sign(payload, &key).unwrap();
        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires));

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));

        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).unwrap();
        prop_assert_eq!(decoded, ticket.clone());

        // At expiry, verification must fail closed.
        prop_assert!(ticket.verify(Some(expires)).is_err());

        // Tampering with any signed field must invalidate signature verification.
        let mut tampered = ticket.clone();
        tampered.facts_hash[0] ^= 0xFF;
        prop_assert!(tampered.verify(Some(issued_at_ms)).is_err());

        // Saturating overflow check near u64::MAX.
        let max_payload = build_payload(
            seed,
            world_suffix,
            inst_suffix,
            port,
            u64::MAX - 10,
            1_000,
            path_idx,
        );
        let max_ticket = Shape2Ticket::sign(max_payload, &key).unwrap();
        prop_assert_eq!(max_ticket.expires_at_ms(), u64::MAX);
    }

    /// `LanGameDirectory` clamps zero capacity to 1, never exceeds `max_entries`,
    /// rejects signer takeover and stale re-announcements for the same
    /// `(world_id, instance_id)`, and evicts expired entries cleanly.
    #[test]
    fn lan_game_directory_enforces_capacity_signer_binding_and_expiry(
        raw_cap in 0usize..5,
        count in 1usize..8,
        base_time in 10_000u64..50_000,
    ) {
        let mut dir = LanGameDirectory::new(raw_cap);
        let effective_cap = raw_cap.max(1);
        prop_assert_eq!(dir.max_entries(), effective_cap);
        prop_assert!(dir.is_empty());

        let key_a = SigningKey::from_bytes(&[11u8; 32]);
        let key_b = SigningKey::from_bytes(&[22u8; 32]);

        for i in 0..count {
            let now = base_time + (i as u64) * 10;
            let payload = build_payload(
                (i as u8) + 1,
                1,
                i as u16,
                4000 + (i as u16),
                now,
                5_000,
                i as u8,
            );
            let ticket = Shape2Ticket::sign(payload, &key_a).unwrap();
            prop_assert_eq!(
                dir.upsert_ticket(ticket, format!("Room {i}"), 1, 4, now),
                Ok(())
            );
            prop_assert!(dir.len() <= effective_cap);
        }

        // Pick one currently stored entry and verify signer mismatch & stale rejection.
        let live_entries = dir.list();
        prop_assert!(!live_entries.is_empty());
        let sample = live_entries[0].ticket.clone();

        // Different signer claiming the same (world_id, instance_id) must fail.
        let mut spoof_payload = build_payload(
            99,
            1,
            0,
            5555,
            sample.issued_at_ms + 1,
            5_000,
            0,
        );
        spoof_payload.world_id = sample.world_id.clone();
        spoof_payload.instance_id = sample.instance_id.clone();
        let spoof_ticket = Shape2Ticket::sign(spoof_payload, &key_b).unwrap();
        prop_assert!(matches!(
            dir.upsert_ticket(spoof_ticket, "Spoof", 1, 4, sample.issued_at_ms + 1),
            Err(LanTicketError::SignerMismatch { .. })
        ), "expected Err(SignerMismatch)");

        // Same signer with an older issued_at_ms must be refused as StaleTicket.
        let mut stale_payload = build_payload(
            11,
            1,
            0,
            5556,
            sample.issued_at_ms - 1,
            5_000,
            0,
        );
        stale_payload.world_id = sample.world_id.clone();
        stale_payload.instance_id = sample.instance_id.clone();
        let stale_ticket = Shape2Ticket::sign(stale_payload, &key_a).unwrap();
        prop_assert!(matches!(
            dir.upsert_ticket(stale_ticket, "Stale", 1, 4, sample.issued_at_ms + 1),
            Err(LanTicketError::StaleTicket { .. })
        ), "expected Err(StaleTicket)");

        // Advancing past all TTLs evicts every entry.
        let far_future = base_time + (count as u64) * 10 + 10_000;
        let evicted = dir.evict_expired(far_future);
        prop_assert!(evicted >= 1);
        prop_assert!(dir.is_empty());
    }
}
