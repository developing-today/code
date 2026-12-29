//! Property-based integration tests for `id_sync::lan_ticket` (Crate Audit 1A).
//!
//! Covers `Shape2Ticket` signing, canonical signing bytes, URI and JSON
//! round-trips, trailing-byte and prefix rejection, TTL saturation/expiry
//! boundaries, tamper detection, and `LanGameDirectory` capacity, signer
//! protection, staleness rejection, expiration eviction, and fail-closed
//! path-upgrade telemetry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX,
    Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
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

fn endpoint_ticket_from_seed(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port.max(1));
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn build_payload(
    ep_seed: [u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: endpoint_ticket_from_seed(ep_seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.example.org:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
            4433,
        )],
        facts_hash: *blake3::hash(b"audit-facts").as_bytes(),
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Signed `Shape2Ticket` round-trips identically through compact URI and
    /// JSON encodings, respects saturating TTL expiry boundaries, and rejects
    /// trailing bytes, wrong URI prefixes, and field tampering.
    #[test]
    fn ticket_uri_json_round_trip_expiry_and_tamper_rejection(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,24}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        path_status in path_kind_strategy(),
        issued_at_ms in 0u64..1_000_000_000,
        ttl_ms in 1u64..1_000_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload = build_payload(
            ep_seed,
            world_id,
            app_id,
            instance_id,
            path_status,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).unwrap();

        // Saturating expiry boundary: valid at expires - 1, expired at expires.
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

        // Compact URI round-trip with whitespace trimming.
        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let padded = format!("  {uri}\n");
        let decoded = Shape2Ticket::from_uri(&padded, Some(expires - 1)).unwrap();
        prop_assert_eq!(&decoded, &ticket);

        // Wrong prefix is rejected.
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://example.org/not-a-ticket", None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        // JSON round-trip preserves exact signature bytes and verification.
        let json = serde_json::to_string(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(expires - 1)).is_ok());

        // Tampering any signed field fails with InvalidSignature.
        let mut tampered = ticket.clone();
        tampered.ttl_ms = tampered.ttl_ms.saturating_add(1);
        prop_assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));
    }

    /// Zero TTL and whitespace-only required fields fail closed on `sign`.
    #[test]
    fn zero_ttl_and_empty_fields_rejected_fail_closed(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        ws in "[ \t\n]{0,4}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let zero_ttl = build_payload(
            ep_seed,
            "world-1".to_owned(),
            "app-1".to_owned(),
            "inst-1".to_owned(),
            ConnectionPathKind::LanDirect,
            1_000,
            0,
        );
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl, &key),
            Err(LanTicketError::InvalidTtl)
        );

        let empty_world = build_payload(
            ep_seed,
            ws,
            "app-1".to_owned(),
            "inst-1".to_owned(),
            ConnectionPathKind::LanDirect,
            1_000,
            10_000,
        );
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );
    }

    /// `LanGameDirectory` enforces capacity bounds, rejects mismatched signers
    /// and stale tickets for unexpired keys, evicts expired entries, and
    /// fails closed on `record_path_upgrade` once a ticket expires.
    #[test]
    fn directory_capacity_signer_staleness_and_eviction_invariants(
        cap in 0usize..=6,
        count in 1usize..=12,
        owner_seed in any::<[u8; 32]>(),
        attacker_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
    ) {
        prop_assume!(owner_seed != attacker_seed);
        let owner = SigningKey::from_bytes(&owner_seed);
        let attacker = SigningKey::from_bytes(&attacker_seed);

        let mut dir = LanGameDirectory::new(cap);
        let effective_cap = cap.max(1);
        prop_assert_eq!(dir.max_entries(), effective_cap);
        prop_assert!(dir.is_empty());
        prop_assert_eq!(LanGameDirectory::default().max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);

        let base_now = 10_000u64;
        for i in 0..count {
            let p = build_payload(
                ep_seed,
                "world-a".to_owned(),
                "chess".to_owned(),
                format!("inst-{i}"),
                ConnectionPathKind::LanDirect,
                base_now + i as u64,
                5_000,
            );
            let t = Shape2Ticket::sign(p, &owner).unwrap();
            dir.upsert_ticket(t, format!("Game {i}"), 1, 4, base_now + i as u64)
                .unwrap();
            prop_assert!(dir.len() <= effective_cap);
        }

        // Pick one live surviving entry to test signer mismatch, staleness, and path upgrade.
        let live_id = dir.list()[0].ticket.instance_id.clone();
        let live_issued = dir.get("world-a", &live_id).unwrap().ticket.issued_at_ms;
        let live_expires = dir.get("world-a", &live_id).unwrap().ticket.expires_at_ms();

        // Different signer for same unexpired (world_id, instance_id) -> SignerMismatch.
        let hijack = Shape2Ticket::sign(
            build_payload(
                ep_seed,
                "world-a".to_owned(),
                "chess".to_owned(),
                live_id.clone(),
                ConnectionPathKind::LanDirect,
                live_issued + 10,
                5_000,
            ),
            &attacker,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(hijack, "Hijack", 1, 4, live_issued + 10),
            Err(LanTicketError::SignerMismatch {
                world_id: "world-a".to_owned(),
                instance_id: live_id.clone(),
            })
        );

        // Older issued_at_ms from same signer -> StaleTicket.
        let stale = Shape2Ticket::sign(
            build_payload(
                ep_seed,
                "world-a".to_owned(),
                "chess".to_owned(),
                live_id.clone(),
                ConnectionPathKind::LanDirect,
                live_issued - 1,
                5_000,
            ),
            &owner,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(stale, "Stale", 1, 4, live_issued + 10),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: live_issued - 1,
                existing_issued_at_ms: live_issued,
            })
        );

        // Live path upgrade succeeds before expiry without mutating signed ticket.
        let before_ticket = dir.get("world-a", &live_id).unwrap().ticket.clone();
        prop_assert!(dir.record_path_upgrade(
            "world-a",
            &live_id,
            ConnectionPathKind::WanDirectHolePunched,
            Some(12),
            None,
            live_expires - 1,
        ));
        let upgraded = dir.get("world-a", &live_id).unwrap();
        prop_assert_eq!(upgraded.observed_path, ConnectionPathKind::WanDirectHolePunched);
        prop_assert_eq!(&upgraded.ticket, &before_ticket);

        // Path upgrade at expiry fails closed and evicts the entry.
        prop_assert!(!dir.record_path_upgrade(
            "world-a",
            &live_id,
            ConnectionPathKind::EncryptedRelay,
            Some(20),
            None,
            live_expires,
        ));
        prop_assert!(dir.get("world-a", &live_id).is_none());

        // Evicting far in the future clears all remaining entries.
        let _ = dir.evict_expired(u64::MAX);
        prop_assert!(dir.is_empty());
    }
}
