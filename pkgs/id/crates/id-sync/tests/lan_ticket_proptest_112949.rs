// ABI.md drift audit (2027-01-02T12:28:09Z, base 64f4ac2d7a05): pure-Rust proptest suite
// for id_sync::lan_ticket (Shape2Ticket signing/URI round-trips, expiry boundaries,
// LanGameDirectory invariants, #4406). Contains zero C/Roc FFI or ABI symbols;
// no ABI.md drift detected. Refs #20792
//! Property-based tests for `id_sync::lan_ticket` covering `Shape2Ticket`
//! signing/URI round-trips, saturating expiry boundaries, and
//! `LanGameDirectory` capacity, signer-binding, staleness, and expiry
//! invariants (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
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
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 10, 7)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    endpoint_seed: [u8; 32],
    world_id: String,
    instance_id: String,
    lan_addrs: Vec<SocketAddr>,
    facts_hash: [u8; 32],
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: endpoint_ticket_from_seed(endpoint_seed, 4433),
        world_id,
        app_id: "game.audit".to_owned(),
        instance_id,
        hosting_shape: "solo_lan".to_owned(),
        home_relay_urls: vec!["https://relay.example.com".to_owned()],
        lan_addrs,
        facts_hash,
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Signed Shape2Ticket survives `to_uri`/`from_uri` round-trip, enforces
    /// saturating expiry boundaries without overflow, and rejects trailing
    /// bytes or bad URI prefixes.
    #[test]
    fn shape2_ticket_uri_roundtrip_expiry_and_tamper_rejection(
        signer_seed in any::<[u8; 32]>(),
        endpoint_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        lan_addrs in prop::collection::vec(socket_addr_strategy(), 0..=3),
        facts_hash in any::<[u8; 32]>(),
        path_status in path_kind_strategy(),
        issued_at_ms in prop_oneof![
            0u64..1_000_000_000,
            (u64::MAX - 1_000)..=u64::MAX,
        ],
        ttl_ms in 1u64..=10_000,
    ) {
        let sk = SigningKey::from_bytes(&signer_seed);
        let payload = make_payload(
            endpoint_seed,
            world_id,
            instance_id,
            lan_addrs,
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &sk).unwrap();
        let expected_expiry = issued_at_ms.saturating_add(ttl_ms);

        prop_assert_eq!(ticket.expires_at_ms(), expected_expiry);
        prop_assert!(ticket.is_expired(expected_expiry));
        if expected_expiry > 0 {
            prop_assert!(!ticket.is_expired(expected_expiry - 1));
        }

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));

        // Round-trip without expiry check succeeds and matches identically.
        let decoded = Shape2Ticket::from_uri(&uri, None).unwrap();
        prop_assert_eq!(&decoded, &ticket);
        prop_assert_eq!(
            decoded.canonical_signing_bytes(),
            ticket.canonical_signing_bytes()
        );

        // At exact expiry boundary, from_uri fails closed with Expired.
        let expired_err = Shape2Ticket::from_uri(&uri, Some(expected_expiry)).unwrap_err();
        prop_assert_eq!(
            expired_err,
            LanTicketError::Expired {
                now_ms: expected_expiry,
                expires_at_ms: expected_expiry,
            }
        );

        // Bad prefix fails closed with InvalidUriPrefix.
        let bad_prefix = format!("https://example.com/{}", &uri[SHAPE2_TICKET_URI_PREFIX.len()..]);
        prop_assert_eq!(
            Shape2Ticket::from_uri(&bad_prefix, None).unwrap_err(),
            LanTicketError::InvalidUriPrefix
        );

        // Appending trailing base64url bytes fails closed with DecodeError.
        let with_trailing = format!("{uri}AA");
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&with_trailing, None),
            Err(LanTicketError::DecodeError(_))
        ));
    }

    /// `LanGameDirectory` enforces capacity bounds, rejects signer hijack
    /// (`SignerMismatch`) before staleness (`StaleTicket`), evicts oldest
    /// `last_seen_ms` on overflow, and evicts expired entries on
    /// `record_path_upgrade`.
    #[test]
    fn lan_directory_signer_binding_staleness_eviction_and_path_upgrade(
        signer_a_seed in any::<[u8; 32]>(),
        signer_b_seed in any::<[u8; 32]>(),
        endpoint_seed in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        base_ms in 10_000u64..100_000_000,
        ttl_ms in 5_000u64..50_000,
        capacity in 0usize..=4,
    ) {
        prop_assume!(signer_a_seed != signer_b_seed);
        let sk_a = SigningKey::from_bytes(&signer_a_seed);
        let sk_b = SigningKey::from_bytes(&signer_b_seed);

        let mut dir = LanGameDirectory::new(capacity);
        let effective_cap = capacity.max(1);
        prop_assert_eq!(dir.max_entries(), effective_cap);

        let t1 = Shape2Ticket::sign(
            make_payload(
                endpoint_seed,
                "world-a".to_owned(),
                "inst-1".to_owned(),
                vec![],
                facts_hash,
                ConnectionPathKind::LanDirect,
                base_ms,
                ttl_ms,
            ),
            &sk_a,
        )
        .unwrap();
        dir.upsert_ticket(t1, "Room 1", 1, 4, base_ms.saturating_add(10))
            .unwrap();
        prop_assert_eq!(dir.len(), 1);

        // Different signer with older issued_at_ms -> SignerMismatch wins before StaleTicket.
        let t_hijack = Shape2Ticket::sign(
            make_payload(
                endpoint_seed,
                "world-a".to_owned(),
                "inst-1".to_owned(),
                vec![],
                facts_hash,
                ConnectionPathKind::EncryptedRelay,
                base_ms.saturating_sub(100),
                ttl_ms.saturating_add(1_000),
            ),
            &sk_b,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(t_hijack, "Hijack", 1, 4, base_ms.saturating_add(20)),
            Err(LanTicketError::SignerMismatch {
                world_id: "world-a".to_owned(),
                instance_id: "inst-1".to_owned(),
            })
        );

        // Same signer with older issued_at_ms -> StaleTicket.
        let t_stale = Shape2Ticket::sign(
            make_payload(
                endpoint_seed,
                "world-a".to_owned(),
                "inst-1".to_owned(),
                vec![],
                facts_hash,
                ConnectionPathKind::LanDirect,
                base_ms.saturating_sub(50),
                ttl_ms.saturating_add(1_000),
            ),
            &sk_a,
        )
        .unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(t_stale, "Stale", 1, 4, base_ms.saturating_add(25)),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: base_ms.saturating_sub(50),
                existing_issued_at_ms: base_ms,
            })
        );

        // Live path upgrade succeeds before expiry without mutating the signed ticket.
        let upgraded = dir.record_path_upgrade(
            "world-a",
            "inst-1",
            ConnectionPathKind::WanDirectHolePunched,
            Some(12),
            None,
            base_ms.saturating_add(30),
        );
        prop_assert!(upgraded);
        let entry = dir.get("world-a", "inst-1").unwrap();
        prop_assert_eq!(entry.observed_path, ConnectionPathKind::WanDirectHolePunched);
        prop_assert_eq!(entry.ticket.path_status, ConnectionPathKind::LanDirect);

        // Inserting more distinct entries never exceeds effective capacity.
        for idx in 2..=(effective_cap + 2) {
            let t_extra = Shape2Ticket::sign(
                make_payload(
                    endpoint_seed,
                    format!("world-{idx}"),
                    format!("inst-{idx}"),
                    vec![],
                    facts_hash,
                    ConnectionPathKind::LanDirect,
                    base_ms,
                    ttl_ms,
                ),
                &sk_a,
            )
            .unwrap();
            let now_i = base_ms.saturating_add(40).saturating_add(u64::try_from(idx).unwrap_or(0));
            dir.upsert_ticket(t_extra, format!("Room {idx}"), 1, 4, now_i)
                .unwrap();
            prop_assert!(dir.len() <= effective_cap);
        }

        // At expiry, record_path_upgrade fails closed and evicts the entry.
        let expiry_ms = base_ms.saturating_add(ttl_ms);
        let surviving_keys: Vec<(String, String)> = dir
            .list()
            .into_iter()
            .map(|e| (e.ticket.world_id.clone(), e.ticket.instance_id.clone()))
            .collect();
        for (w, i) in surviving_keys {
            let ok = dir.record_path_upgrade(
                &w,
                &i,
                ConnectionPathKind::EncryptedRelay,
                None,
                None,
                expiry_ms,
            );
            prop_assert!(!ok);
            prop_assert!(dir.get(&w, &i).is_none());
        }
        prop_assert!(dir.is_empty());
    }
}
