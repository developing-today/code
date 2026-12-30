//! Run 38 cross-module property-based tests for `lan_ticket` and `graph_frontier` (Refs #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use id_sync::relay_gate::MembershipFrontier;
use proptest::prelude::*;

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn make_endpoint_ticket(seed: [u8; 32]) -> String {
    let secret = iroh::SecretKey::from_bytes(&seed);
    let addr = iroh::EndpointAddr::new(secret.public());
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    endpoint_seed: [u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    facts_hash: [u8; 32],
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
    port: u16,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(endpoint_seed),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "solo_lan".to_owned(),
        home_relay_urls: vec!["https://relay.example.com".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)),
            port,
        )],
        facts_hash,
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `Shape2Ticket` signing, URI roundtrip, expiry boundary, trailing-byte
    /// rejection, and signature tamper checks hold across arbitrary inputs.
    #[test]
    fn lan_ticket_sign_verify_uri_roundtrip_and_tamper_invariants(
        signer_seed in prop::array::uniform32(any::<u8>()),
        endpoint_seed in prop::array::uniform32(any::<u8>()),
        facts_hash in prop::array::uniform32(any::<u8>()),
        world_id in "[a-z0-9_-]{1,16}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        path_status in arb_path_kind(),
        issued_at_ms in 1_000u64..10_000_000,
        ttl_ms in 1u64..600_000,
        port in 1024u16..65000,
    ) {
        prop_assert!(!SHAPE2_TICKET_DOMAIN.is_empty());
        prop_assert!(DEFAULT_LAN_DIRECTORY_CAPACITY >= 1);

        let sk = SigningKey::from_bytes(&signer_seed);
        let payload = make_payload(
            endpoint_seed,
            world_id,
            app_id,
            instance_id,
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
            port,
        );
        let ticket = Shape2Ticket::sign(payload, &sk).expect("valid payload signs");
        let expires_at = issued_at_ms.saturating_add(ttl_ms);

        prop_assert_eq!(ticket.expires_at_ms(), expires_at);
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(!ticket.is_expired(expires_at - 1));
        prop_assert!(ticket.is_expired(expires_at));

        prop_assert!(ticket.verify(Some(issued_at_ms)).is_ok());
        prop_assert_eq!(
            ticket.verify(Some(expires_at)),
            Err(LanTicketError::Expired {
                now_ms: expires_at,
                expires_at_ms: expires_at,
            })
        );

        // URI roundtrip preserves ticket byte-for-byte.
        let uri = ticket.to_uri().expect("to_uri succeeds");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).expect("from_uri succeeds");
        prop_assert_eq!(&decoded, &ticket);

        // Wrong prefix fails with InvalidUriPrefix.
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://example.com/not-a-ticket", None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        // Tampering any signed field invalidates the Ed25519 signature.
        let mut tampered = ticket;
        tampered.facts_hash[0] ^= 0xFF;
        prop_assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));
    }

    /// `LanGameDirectory` enforces capacity clamping, signer pinning,
    /// monotonic `issued_at_ms`, immutable ticket storage during
    /// `record_path_upgrade`, and fail-closed eviction on expiry.
    #[test]
    fn lan_game_directory_capacity_signer_pinning_stale_and_upgrade_invariants(
        signer_a_seed in 1u8..=100,
        signer_b_seed in 101u8..=200,
        endpoint_seed in prop::array::uniform32(any::<u8>()),
        facts_hash in prop::array::uniform32(any::<u8>()),
        world_id in "[a-z0-9]{1,12}",
        inst1 in "[a-z0-9]{1,8}",
        inst2 in "[a-z0-9]{1,8}",
        issued_at_ms in 10_000u64..1_000_000,
        ttl_ms in 100u64..100_000,
        upgrade_path in arb_path_kind(),
    ) {
        let mut dir = LanGameDirectory::new(0);
        prop_assert_eq!(dir.max_entries(), 1);
        prop_assert!(dir.is_empty());

        let sk_a = SigningKey::from_bytes(&[signer_a_seed; 32]);
        let sk_b = SigningKey::from_bytes(&[signer_b_seed; 32]);

        let t1 = Shape2Ticket::sign(make_payload(
                endpoint_seed,
                world_id.clone(),
                "app-1".to_owned(),
                inst1.clone(),
                facts_hash,
                ConnectionPathKind::EncryptedRelay,
                issued_at_ms,
                ttl_ms,
                7777,
            ), &sk_a)
        .expect("t1 signs");

        dir.upsert_ticket(t1.clone(), "World One", 1, 4, issued_at_ms)
            .expect("initial upsert succeeds");
        prop_assert_eq!(dir.len(), 1);

        // Signer mismatch on same (world_id, instance_id) fails closed.
        let t1_wrong_signer = Shape2Ticket::sign(make_payload(
                endpoint_seed,
                world_id.clone(),
                "app-1".to_owned(),
                inst1.clone(),
                facts_hash,
                ConnectionPathKind::EncryptedRelay,
                issued_at_ms + 1,
                ttl_ms,
                7777,
            ), &sk_b)
        .expect("t1_wrong_signer signs");
        prop_assert_eq!(
            dir.upsert_ticket(t1_wrong_signer, "Hijack", 1, 4, issued_at_ms + 1),
            Err(LanTicketError::SignerMismatch {
                world_id: world_id.clone(),
                instance_id: inst1.clone(),
            })
        );

        // Stale issued_at_ms from same signer fails closed.
        let t1_stale = Shape2Ticket::sign(make_payload(
                endpoint_seed,
                world_id.clone(),
                "app-1".to_owned(),
                inst1.clone(),
                facts_hash,
                ConnectionPathKind::EncryptedRelay,
                issued_at_ms - 1,
                ttl_ms + 10,
                7777,
            ), &sk_a)
        .expect("t1_stale signs");
        prop_assert_eq!(
            dir.upsert_ticket(t1_stale, "Stale", 1, 4, issued_at_ms),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: issued_at_ms - 1,
                existing_issued_at_ms: issued_at_ms,
            })
        );

        // Path upgrade updates observed_path without mutating the signed ticket.
        let upgraded = dir.record_path_upgrade(
            &world_id,
            &inst1,
            upgrade_path,
            Some(12),
            Some("192.168.1.10:7777".to_owned()),
            issued_at_ms + 5,
        );
        prop_assert!(upgraded);
        let entry = dir.get(&world_id, &inst1).expect("entry present");
        prop_assert_eq!(entry.observed_path, upgrade_path);
        prop_assert_eq!(&entry.ticket, &t1);

        // Inserting a second distinct instance respects max_entries == 1.
        let distinct_inst = format!("{inst2}-b");
        if distinct_inst != inst1 {
            let t2 = Shape2Ticket::sign(make_payload(
                    endpoint_seed,
                    world_id.clone(),
                    "app-1".to_owned(),
                    distinct_inst.clone(),
                    facts_hash,
                    ConnectionPathKind::LanDirect,
                    issued_at_ms + 10,
                    ttl_ms,
                    7778,
                ), &sk_b)
            .expect("t2 signs");
            dir.upsert_ticket(t2, "World Two", 2, 8, issued_at_ms + 10)
                .expect("t2 upsert succeeds");
            prop_assert_eq!(dir.len(), 1);
            prop_assert!(dir.get(&world_id, &distinct_inst).is_some());

            // Expired path upgrade fails closed and evicts the entry.
            let after_expiry = issued_at_ms + 10 + ttl_ms;
            prop_assert!(!dir.record_path_upgrade(
                &world_id,
                &distinct_inst,
                ConnectionPathKind::LanDirect,
                Some(5),
                None,
                after_expiry,
            ));
            prop_assert!(dir.is_empty());
        }
    }

    /// `GraphFrontier` fails closed for malformed origins, non-hash groups,
    /// and unknown groups on an empty `SharedEventStore`.
    #[test]
    fn graph_frontier_fail_closed_authorization_invariants(
        raw_origin in ".{0,80}",
        raw_group in ".{0,80}",
        origin_bytes in prop::array::uniform32(any::<u8>()),
        group_bytes in prop::array::uniform32(any::<u8>()),
    ) {
        // EventStore::new was removed; open a tempdir-backed store
        // (pattern from graph_frontier_proptests.rs).
        let dir = tempfile::tempdir().unwrap();
        let store = SharedEventStore::new(
            EventStore::open(dir.path(), id_core::waiting::WaitingLimits::default(), 0).unwrap(),
        );
        let frontier = GraphFrontier::new(store);

        prop_assert!(!frontier.is_authorized(&raw_origin, &raw_group));

        let hex_origin: String = origin_bytes.iter().map(|b| format!("{b:02x}")).collect();
        let hex_group: String = group_bytes.iter().map(|b| format!("{b:02x}")).collect();
        prop_assert!(!frontier.is_authorized(&hex_origin, &hex_group));
    }
}
