//! Cross-module property-based tests for `lan_ticket` and `profile_negotiation`.
//!
//! Producer batch `20261223-231000` (Rank #2, seed `4df2889565f344fb`).
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use id_sync::profile_negotiation::{
    InterestScope, NegotiationConfig, NegotiationError, ProfileSession, QosTier, SessionRole,
    SessionState, SyncState, WireProfile,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn arb_wire_profile() -> impl Strategy<Value = WireProfile> {
    prop_oneof![
        Just(WireProfile::Thin),
        Just(WireProfile::Standard),
        Just(WireProfile::Rich),
        Just(WireProfile::Server),
    ]
}

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn endpoint_ticket_from_seed(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 10)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Shape2Ticket` signing, URI encoding, JSON serialization, and saturating TTL
    /// expiry boundaries round-trip identically and fail closed at exact expiry.
    #[test]
    fn lan_ticket_sign_uri_json_roundtrip_and_expiry_boundary(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        port in 1024u16..=65535,
        world_id in "[a-z0-9_-]{1,20}",
        app_id in "[a-z0-9_-]{1,16}",
        instance_id in "[a-z0-9_-]{1,16}",
        facts_hash in any::<[u8; 32]>(),
        path_status in arb_path_kind(),
        issued_at_ms in 0u64..=(u64::MAX - 10_000),
        ttl_ms in 1u64..=10_000,
    ) {
        prop_assert_eq!(SHAPE2_TICKET_DOMAIN, b"developing-today/id/shape2-lan-ticket/v1\0");
        prop_assert_eq!(SHAPE2_TICKET_URI_PREFIX, "id-ticket://v2/");
        prop_assert_eq!(DEFAULT_LAN_DIRECTORY_CAPACITY, 256);
        prop_assert_eq!(LanGameDirectory::new(0).max_entries(), 1);

        let signing_key = SigningKey::from_bytes(&key_seed);
        let payload = Shape2TicketPayload {
            endpoint_ticket: endpoint_ticket_from_seed(ep_seed, port),
            world_id,
            app_id,
            instance_id,
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: vec!["https://relay.example.test:3340".to_owned()],
            lan_addrs: Vec::new(),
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
        prop_assert!(ticket.verify(Some(issued_at_ms)).is_ok());
        prop_assert_eq!(
            ticket.verify(Some(expires_at)),
            Err(LanTicketError::Expired {
                now_ms: expires_at,
                expires_at_ms: expires_at,
            })
        );

        let uri = ticket.to_uri().unwrap();
        let from_uri = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).unwrap();
        prop_assert_eq!(&from_uri, &ticket);

        let json = serde_json::to_vec(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_slice(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);
    }

    /// `WireProfile`, `QosTier`, and `SyncState` wire discriminants round-trip cleanly
    /// and fail closed on unknown wire bytes.
    #[test]
    fn profile_negotiation_wire_discriminants_and_unknown_rejection(raw in any::<u8>()) {
        for p in [
            WireProfile::Thin,
            WireProfile::Standard,
            WireProfile::Rich,
            WireProfile::Server,
        ] {
            prop_assert_eq!(WireProfile::from_wire(p.wire()), Some(p));
        }
        if raw >= 4 {
            prop_assert_eq!(WireProfile::from_wire(raw), None);
        }

        for q in [
            QosTier::ControlCritical,
            QosTier::StateReliable,
            QosTier::PresenceBestEffort,
            QosTier::BulkBackfill,
        ] {
            prop_assert_eq!(QosTier::from_wire(q.wire()), Some(q));
        }

        for s in [SyncState::Live, SyncState::Stale, SyncState::OfflineAuthored] {
            prop_assert_eq!(SyncState::from_wire(s.wire()), Some(s));
        }
    }

    /// `InterestScope` canonical encoding round-trips and enforces `WireProfile::Thin`
    /// single-room restriction while permitting `Global` on `Standard`.
    #[test]
    fn profile_negotiation_interest_scope_roundtrip_and_thin_bounds(
        room_a in "[a-z0-9][a-z0-9_-]{0,16}",
        room_b in "[a-z0-9][a-z0-9_-]{0,16}",
    ) {
        prop_assert!(matches!(
            InterestScope::Global.validate_for_profile(WireProfile::Thin),
            Err(NegotiationError::InterestViolation(_))
        ));
        prop_assert!(InterestScope::Global.validate_for_profile(WireProfile::Standard).is_ok());

        let single = InterestScope::Rooms(vec![room_a.clone()]);
        let enc = single.encode_canonical().unwrap();
        let dec = InterestScope::decode_canonical(&enc).unwrap();
        prop_assert_eq!(dec, single);

        if room_a != room_b {
            let multi = InterestScope::Rooms(vec![room_a, room_b]);
            prop_assert!(matches!(
                multi.validate_for_profile(WireProfile::Thin),
                Err(NegotiationError::InterestViolation(_))
            ));
        }
    }

    /// Cross-module bridge: a verified `Shape2Ticket`'s signer key and world context drive
    /// a `ProfileSession` initiator/responder handshake with duplicate-hello refusal.
    #[test]
    fn cross_module_lan_ticket_to_profile_session_handshake(
        profile in arb_wire_profile(),
        client_seed in any::<[u8; 32]>(),
        server_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        nonce in any::<[u8; 16]>(),
        ts_ms in 1_000u64..10_000_000,
    ) {
        let server_key = SigningKey::from_bytes(&server_seed);
        let server_id = server_key.verifying_key().to_bytes();
        let client_id = SigningKey::from_bytes(&client_seed).verifying_key().to_bytes();

        let ticket = Shape2Ticket::sign(
            Shape2TicketPayload {
                endpoint_ticket: endpoint_ticket_from_seed(ep_seed, 4242),
                world_id: "lan-world".to_owned(),
                app_id: "app-1".to_owned(),
                instance_id: "inst-1".to_owned(),
                hosting_shape: "friend_ticket".to_owned(),
                home_relay_urls: Vec::new(),
                lan_addrs: Vec::new(),
                facts_hash: [0xAB; 32],
                path_status: ConnectionPathKind::LanDirect,
                issued_at_ms: ts_ms,
                ttl_ms: 60_000,
            },
            &server_key,
        )
        .unwrap();
        prop_assert!(ticket.verify(Some(ts_ms)).is_ok());

        let mut initiator = ProfileSession::new(
            SessionRole::Initiator,
            NegotiationConfig::for_profile(profile),
            false,
        )
        .unwrap();
        let mut responder = ProfileSession::new(
            SessionRole::Responder,
            NegotiationConfig::server_all_profiles(),
            false,
        )
        .unwrap();

        let hello = initiator
            .start_hello(client_id, Some(server_id), ts_ms, nonce)
            .unwrap();
        let (_server_active, accept) = responder
            .accept_hello_frame(&hello, server_id, Some(client_id), ts_ms + 1)
            .unwrap();
        prop_assert_eq!(
            responder.accept_hello_frame(&hello, server_id, Some(client_id), ts_ms + 2),
            Err(NegotiationError::DuplicateNegotiation)
        );
        let _client_active = initiator.handle_response_frame(&accept).unwrap();
        prop_assert!(matches!(initiator.state(), SessionState::Active(_)));
        prop_assert!(matches!(responder.state(), SessionState::Active(_)));
    }
}
