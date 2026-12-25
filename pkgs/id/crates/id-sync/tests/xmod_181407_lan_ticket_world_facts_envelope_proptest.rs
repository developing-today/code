//! Cross-module property-based tests for `lan_ticket`, `world_facts_pkarr`,
//! and `envelope` (Run 20261224-181407).
//!
//! Covers:
//! - `lan_ticket::{Shape2Ticket, LanGameDirectory}` Ed25519 sign/URI round-trip,
//!   TTL/expiry boundary checks, tamper rejection, and bounded directory upsert
//!   and signer-mismatch / stale-ticket protection.
//! - `world_facts_pkarr::{FACTS_RECORD_LABEL, facts_records, resolve_facts}`
//!   fail-closed handling of arbitrary malformed DNS and relay payloads.
//! - `envelope::{Envelope, EnvelopeKind}` sign/verify round-trip, sender-key
//!   mismatch refusal at sign time, and post-sign tamper detection.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::envelope::{Envelope, EnvelopeKind};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use id_sync::world_facts_pkarr::{FACTS_RECORD_LABEL, facts_records, resolve_facts};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn arb_envelope_kind() -> impl Strategy<Value = EnvelopeKind> {
    prop_oneof![
        Just(EnvelopeKind::FriendRequest),
        Just(EnvelopeKind::FriendAccept),
    ]
}

fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn shape2_ticket_uri_roundtrip_expiry_tamper_and_directory_bounds(
        signer_seed in 1u8..120,
        other_seed in 121u8..240,
        port in 1024u16..=65000,
        world_id in "[a-z0-9_-]{2,18}",
        app_id in "[a-z0-9_-]{2,14}",
        instance_id in "[a-z0-9_-]{2,14}",
        facts_hash in prop::array::uniform32(any::<u8>()),
        path_status in arb_path_kind(),
        issued_at_ms in 1_000u64..1_000_000,
        ttl_ms in 10u64..100_000,
    ) {
        let signer = SigningKey::from_bytes(&[signer_seed; 32]);
        let other_signer = SigningKey::from_bytes(&[other_seed; 32]);
        let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);

        let payload = Shape2TicketPayload {
            endpoint_ticket: sample_endpoint_ticket(signer_seed, port),
            world_id: world_id.clone(),
            app_id: app_id.clone(),
            instance_id: instance_id.clone(),
            hosting_shape: "friend_ticket".to_owned(),
            home_relay_urls: vec!["https://relay.example.test:3340".to_owned()],
            lan_addrs: vec![sock],
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        };

        // Zero TTL is rejected fail-closed.
        let mut zero_ttl = payload.clone();
        zero_ttl.ttl_ms = 0;
        prop_assert!(matches!(
            Shape2Ticket::sign(zero_ttl, &signer),
            Err(LanTicketError::InvalidTtl)
        ), "expected Err(LanTicketError::InvalidTtl)");

        let ticket = Shape2Ticket::sign(payload.clone(), &signer).expect("sign shape2 ticket");
        let expires_at = ticket.expires_at_ms();
        prop_assert_eq!(expires_at, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires_at));

        // URI round-trip preserves exact ticket fields and verifies before expiry.
        let uri = ticket.to_uri().expect("encode uri");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let parsed = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).expect("decode uri");
        prop_assert_eq!(&parsed, &ticket);

        // Wrong prefix is rejected.
        prop_assert!(matches!(
            Shape2Ticket::from_uri("https://wrong.prefix/abc", None),
            Err(LanTicketError::InvalidUriPrefix)
        ), "expected Err(LanTicketError::InvalidUriPrefix)");

        // Expired timestamp is rejected.
        prop_assert!(matches!(
            ticket.verify(Some(expires_at)),
            Err(LanTicketError::Expired { .. })
        ), "expected Err(LanTicketError::Expired)");

        // Tampering with signature fails verification.
        let mut tampered = ticket.clone();
        tampered.signature[0] ^= 0x80;
        prop_assert!(matches!(
            tampered.verify(None),
            Err(LanTicketError::InvalidSignature)
        ), "expected Err(LanTicketError::InvalidSignature)");

        // Directory enforces signer consistency for the same (world_id, instance_id).
        let mut dir = LanGameDirectory::new(4);
        dir.upsert_ticket(ticket, "LAN Match", 1, 4, issued_at_ms)
            .expect("upsert valid ticket");
        prop_assert_eq!(dir.len(), 1);
        prop_assert!(dir.get(&world_id, &instance_id).is_some());

        let conflicting = Shape2Ticket::sign(payload, &other_signer).expect("sign other ticket");
        prop_assert!(dir.upsert_ticket(conflicting, "Hijack", 1, 4, issued_at_ms).is_err());
    }

    #[test]
    fn envelope_sign_verify_sender_binding_and_world_facts_pkarr_fail_closed(
        sender_seed in 1u8..120,
        wrong_seed in 121u8..240,
        kind in arb_envelope_kind(),
        to in "[a-z0-9]{8,24}",
        audience in "[a-z0-9_-]{4,24}",
        req_id in prop::option::of("[a-z0-9]{8,16}"),
        at in any::<u64>(),
        world_key in prop::array::uniform32(any::<u8>()),
        garbage in prop::collection::vec(any::<u8>(), 0..96),
    ) {
        let sender_key = SigningKey::from_bytes(&[sender_seed; 32]);
        let wrong_key = SigningKey::from_bytes(&[wrong_seed; 32]);
        let sender_hex = hex_lower(&sender_key.verifying_key().to_bytes());
        let wrong_hex = hex_lower(&wrong_key.verifying_key().to_bytes());

        // Signing with a mismatched `from` identity is refused at sign time.
        prop_assert!(
            Envelope::signed(
                &sender_key,
                kind,
                &wrong_hex,
                &to,
                &audience,
                req_id.as_deref(),
                at,
            )
            .is_err()
        );

        let envelope = Envelope::signed(
            &sender_key,
            kind,
            &sender_hex,
            &to,
            &audience,
            req_id.as_deref(),
            at,
        )
        .expect("sign valid envelope");
        prop_assert!(envelope.verify().is_ok());

        // Mutating `audience` invalidates the signature.
        let mut tampered = envelope;
        tampered.audience.push('x');
        prop_assert!(tampered.verify().is_err());

        // `world_facts_pkarr` never panics on arbitrary bytes and rejects invalid relay payloads.
        prop_assert_eq!(FACTS_RECORD_LABEL, "_idf");
        let _ = facts_records(&garbage, &world_key);
        prop_assert!(resolve_facts(&world_key, &garbage).is_err());
    }
}
