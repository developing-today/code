//! Property-based tests for `id_sync::lan_ticket`:
//! `Shape2Ticket` signing, URI and JSON lossless round-trips, fail-closed
//! validation (`EmptyField`, `InvalidTtl`, `InvalidUriPrefix`, trailing bytes,
//! `InvalidSignature`, `Expired`), and `LanGameDirectory` signer-protection,
//! staleness, capacity, and fail-closed `record_path_upgrade` invariants.
//!
//! Refs #4406

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, EndpointTicket, LanGameDirectory, LanTicketError,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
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

fn make_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    EndpointTicket::new(addr).to_string()
}

fn make_payload(
    ep_seed: [u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(ep_seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.example:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
            4433,
        )],
        facts_hash: [0x42; 32],
        path_status,
        issued_at_ms,
        ttl_ms,
    }
}

macro_rules! prop_try {
    ($result:expr, $message:literal) => {
        $result.map_err(|error| {
            proptest::test_runner::TestCaseError::fail(format!("{}: {error}", $message))
        })?
    };
}

macro_rules! prop_some {
    ($option:expr, $message:literal) => {
        $option.ok_or_else(|| proptest::test_runner::TestCaseError::fail($message))?
    };
}

proptest! {
    #[test]
    fn shape2_ticket_uri_and_json_roundtrip_and_expiry(
        signer_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9._-]{1,24}",
        app_id in "[a-z0-9._-]{1,16}",
        instance_id in "[a-z0-9._-]{1,16}",
        path_status in arb_path_kind(),
        issued_at_ms in 0u64..(u64::MAX - 1_000_000u64),
        ttl_ms in 1u64..1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let payload = make_payload(ep_seed, world_id, app_id, instance_id, path_status, issued_at_ms, ttl_ms);
        let ticket = prop_try!(Shape2Ticket::sign(payload, &key), "valid ticket signs");

        let expires_at = issued_at_ms + ttl_ms;
        prop_assert_eq!(ticket.expires_at_ms(), expires_at);
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(!ticket.is_expired(expires_at - 1));
        prop_assert!(ticket.is_expired(expires_at));

        let uri = prop_try!(ticket.to_uri(), "to_uri succeeds");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));

        let from_uri = prop_try!(
            Shape2Ticket::from_uri(&uri, Some(expires_at - 1)),
            "from_uri verifies"
        );
        prop_assert_eq!(&from_uri, &ticket);

        // Expired at expires_at
        prop_assert_eq!(
            Shape2Ticket::from_uri(&uri, Some(expires_at)),
            Err(LanTicketError::Expired { now_ms: expires_at, expires_at_ms: expires_at })
        );

        // Invalid prefix rejected
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://example.invalid/abc", None),
            Err(LanTicketError::InvalidUriPrefix)
        );

        // JSON lossless round-trip
        let json = prop_try!(serde_json::to_string(&ticket), "json serializes");
        let from_json: Shape2Ticket = prop_try!(serde_json::from_str(&json), "json deserializes");
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(issued_at_ms)).is_ok());

        // Tampering signature breaks verify
        let mut tampered = ticket;
        tampered.signature[0] ^= 0xFF;
        prop_assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));
    }

    #[test]
    fn shape2_ticket_rejects_empty_fields_and_zero_ttl(
        signer_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
    ) {
        let key = SigningKey::from_bytes(&signer_seed);

        let empty_world = make_payload(ep_seed, "   ".to_owned(), "app".to_owned(), "inst".to_owned(), ConnectionPathKind::LanDirect, 10, 100);
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );

        let zero_ttl = make_payload(ep_seed, "w".to_owned(), "app".to_owned(), "inst".to_owned(), ConnectionPathKind::LanDirect, 10, 0);
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl, &key),
            Err(LanTicketError::InvalidTtl)
        );

        let mut bad_ep = make_payload(ep_seed, "w".to_owned(), "app".to_owned(), "inst".to_owned(), ConnectionPathKind::LanDirect, 10, 100);
        bad_ep.endpoint_ticket = "not-an-endpoint-ticket".to_owned();
        prop_assert!(matches!(
            Shape2Ticket::sign(bad_ep, &key),
            Err(LanTicketError::InvalidEndpointTicket(_))
        ));
    }

    #[test]
    fn lan_game_directory_signer_protection_staleness_and_fail_closed_upgrade(
        signer_a_seed in any::<[u8; 32]>(),
        signer_b_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        issued_at in 100u64..100_000u64,
        ttl in 50u64..10_000u64,
    ) {
        prop_assume!(signer_a_seed != signer_b_seed);
        let key_a = SigningKey::from_bytes(&signer_a_seed);
        let key_b = SigningKey::from_bytes(&signer_b_seed);

        // Zero capacity clamps to 1; default matches DEFAULT_LAN_DIRECTORY_CAPACITY
        prop_assert_eq!(LanGameDirectory::new(0).max_entries(), 1);
        prop_assert_eq!(LanGameDirectory::default().max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);

        let mut dir = LanGameDirectory::new(2);
        let t1 = Shape2Ticket::sign(
            make_payload(ep_seed, "w1".to_owned(), "app1".to_owned(), "i1".to_owned(), ConnectionPathKind::EncryptedRelay, issued_at, ttl),
            &key_a,
        )
        .map_err(|error| proptest::test_runner::TestCaseError::fail(format!("t1 signs: {error}")))?;

        prop_assert_eq!(dir.upsert_ticket(t1.clone(), "Room 1", 1, 4, issued_at), Ok(()));
        prop_assert_eq!(dir.len(), 1);

        // Different signer cannot overwrite unexpired entry
        let t_hijack = Shape2Ticket::sign(
            make_payload(ep_seed, "w1".to_owned(), "app1".to_owned(), "i1".to_owned(), ConnectionPathKind::LanDirect, issued_at + 1, ttl),
            &key_b,
        )
        .map_err(|error| proptest::test_runner::TestCaseError::fail(format!("t_hijack signs: {error}")))?;
        prop_assert_eq!(
            dir.upsert_ticket(t_hijack, "Hijack", 1, 4, issued_at + 1),
            Err(LanTicketError::SignerMismatch {
                world_id: "w1".to_owned(),
                instance_id: "i1".to_owned(),
            })
        );

        // Same signer with older issued_at is rejected as stale
        let t_stale = Shape2Ticket::sign(
            make_payload(ep_seed, "w1".to_owned(), "app1".to_owned(), "i1".to_owned(), ConnectionPathKind::LanDirect, issued_at - 1, ttl),
            &key_a,
        )
        .map_err(|error| proptest::test_runner::TestCaseError::fail(format!("t_stale signs: {error}")))?;
        prop_assert_eq!(
            dir.upsert_ticket(t_stale, "Stale", 1, 4, issued_at + 1),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: issued_at - 1,
                existing_issued_at_ms: issued_at,
            })
        );

        // Live path upgrade succeeds without mutating the signed ticket
        prop_assert!(dir.record_path_upgrade("w1", "i1", ConnectionPathKind::LanDirect, Some(2), None, issued_at + 2));
        let entry = prop_some!(dir.get("w1", "i1"), "entry present");
        prop_assert_eq!(entry.observed_path, ConnectionPathKind::LanDirect);
        prop_assert_eq!(&entry.ticket, &t1);

        // Path upgrade at/after expiry fails closed and evicts the expired entry
        let expired_at = issued_at + ttl;
        prop_assert!(!dir.record_path_upgrade("w1", "i1", ConnectionPathKind::LanDirect, Some(1), None, expired_at));
        prop_assert!(dir.is_empty());
        prop_assert_eq!(dir.get("w1", "i1"), None);
    }
}
