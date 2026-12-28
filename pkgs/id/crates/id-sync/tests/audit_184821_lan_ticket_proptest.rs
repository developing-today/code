#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::lan_ticket` (Run 110).
//!
//! Covers `Shape2Ticket` sign/verify/URI/JSON round-trips, saturating expiry
//! boundary semantics, canonical signing payload tamper rejection, trailing-byte
//! URI rejection, empty-field and zero-TTL fail-closed validation, and
//! `LanGameDirectory` capacity, TTL eviction, anti-hijack (`SignerMismatch`),
//! anti-replay (`StaleTicket`), and fail-closed `record_path_upgrade` invariants.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN, SHAPE2_TICKET_URI_PREFIX,
    Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_ident() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,19}"
}

fn arb_path_kind() -> impl Strategy<Value = ConnectionPathKind> {
    prop_oneof![
        Just(ConnectionPathKind::LanDirect),
        Just(ConnectionPathKind::WanDirectHolePunched),
        Just(ConnectionPathKind::EncryptedRelay),
    ]
}

fn arb_valid_relay_url() -> impl Strategy<Value = String> {
    prop_oneof![
        (1024u16..=65535u16).prop_map(|port| format!("https://relay.example.com:{port}")),
        (1024u16..=65535u16).prop_map(|port| format!("http://127.0.0.1:{port}")),
    ]
}

fn arb_socket_addr() -> impl Strategy<Value = SocketAddr> {
    prop_oneof![
        (any::<[u8; 4]>(), 1u16..=u16::MAX)
            .prop_map(|(octets, port)| SocketAddr::new(IpAddr::V4(Ipv4Addr::from(octets)), port)),
        (any::<[u8; 16]>(), 1u16..=u16::MAX)
            .prop_map(|(octets, port)| SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port)),
    ]
}

fn make_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port.max(1));
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn arb_payload() -> impl Strategy<Value = Shape2TicketPayload> {
    (
        arb_bytes32(),
        1u16..=u16::MAX,
        arb_ident(),
        arb_ident(),
        arb_ident(),
        arb_ident(),
        prop::collection::vec(arb_valid_relay_url(), 0..3),
        prop::collection::vec(arb_socket_addr(), 0..3),
        arb_bytes32(),
        arb_path_kind(),
        any::<u64>(),
        1u64..=u64::MAX,
    )
        .prop_map(
            |(
                ep_seed,
                ep_port,
                world_id,
                app_id,
                instance_id,
                hosting_shape,
                home_relay_urls,
                lan_addrs,
                facts_hash,
                path_status,
                issued_at_ms,
                ttl_ms,
            )| Shape2TicketPayload {
                endpoint_ticket: make_endpoint_ticket(ep_seed, ep_port),
                world_id,
                app_id,
                instance_id,
                hosting_shape,
                home_relay_urls,
                lan_addrs,
                facts_hash,
                path_status,
                issued_at_ms,
                ttl_ms,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn shape2_ticket_sign_verify_uri_and_json_roundtrip(
        key_seed in arb_bytes32(),
        payload in arb_payload(),
        now_probe in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let expected_expiry = payload.issued_at_ms.saturating_add(payload.ttl_ms);

        let ticket = Shape2Ticket::sign(payload, &key).unwrap();
        prop_assert_eq!(ticket.expires_at_ms(), expected_expiry);
        prop_assert_eq!(ticket.is_expired(now_probe), now_probe >= expected_expiry);
        prop_assert!(ticket.canonical_signing_bytes().starts_with(SHAPE2_TICKET_DOMAIN));

        let parsed_ep = ticket.verify(None).unwrap();
        prop_assert_eq!(parsed_ep.to_string(), ticket.endpoint_ticket.clone());

        if expected_expiry > 0 {
            prop_assert!(ticket.verify(Some(expected_expiry - 1)).is_ok());
        }
        prop_assert_eq!(
            ticket.verify(Some(expected_expiry)),
            Err(LanTicketError::Expired {
                now_ms: expected_expiry,
                expires_at_ms: expected_expiry,
            })
        );

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let from_uri = Shape2Ticket::from_uri(&uri, None).unwrap();
        prop_assert_eq!(&from_uri, &ticket);

        let json = serde_json::to_string(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(None).is_ok());
    }

    #[test]
    fn shape2_ticket_tampering_and_malformed_uri_fail_closed(
        key_seed in arb_bytes32(),
        mut other_seed in arb_bytes32(),
        payload in arb_payload(),
        hash_idx in 0usize..32,
        sig_idx in 0usize..64,
        flip_mask in 1u8..=u8::MAX,
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        if other_seed == key_seed {
            other_seed[0] ^= 1;
        }
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let ticket = Shape2Ticket::sign(payload, &key).unwrap();

        let mut bad_hash = ticket.clone();
        bad_hash.facts_hash[hash_idx] ^= flip_mask;
        prop_assert_eq!(bad_hash.verify(None), Err(LanTicketError::InvalidSignature));

        let mut bad_sig = ticket.clone();
        bad_sig.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(bad_sig.verify(None), Err(LanTicketError::InvalidSignature));

        let mut bad_world = ticket.clone();
        bad_world.world_id.push('x');
        prop_assert_eq!(bad_world.verify(None), Err(LanTicketError::InvalidSignature));

        let mut bad_issued = ticket.clone();
        bad_issued.issued_at_ms = bad_issued.issued_at_ms.wrapping_add(1);
        prop_assert_eq!(bad_issued.verify(None), Err(LanTicketError::InvalidSignature));

        let mut wrong_signer = ticket.clone();
        wrong_signer.signer_key = other_key.verifying_key().to_bytes();
        if wrong_signer.signer_key != ticket.signer_key {
            prop_assert_eq!(wrong_signer.verify(None), Err(LanTicketError::InvalidSignature));
        }

        // Trailing bytes appended to postcard encoding fail closed.
        let mut raw = postcard::to_allocvec(&ticket).unwrap();
        raw.extend_from_slice(&trailing);
        let trailing_uri = format!("{SHAPE2_TICKET_URI_PREFIX}{}", URL_SAFE_NO_PAD.encode(raw));
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&trailing_uri, None),
            Err(LanTicketError::DecodeError(_))
        ));

        // Wrong prefix fails closed with InvalidUriPrefix.
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://not-a-ticket.example/abc", None),
            Err(LanTicketError::InvalidUriPrefix)
        );
    }

    #[test]
    fn shape2_ticket_rejects_empty_fields_and_zero_ttl(
        key_seed in arb_bytes32(),
        payload in arb_payload(),
        ws in "[ \t\n]{0,6}",
        field_idx in 0u8..5,
    ) {
        let key = SigningKey::from_bytes(&key_seed);

        let mut zero_ttl = payload.clone();
        zero_ttl.ttl_ms = 0;
        prop_assert_eq!(Shape2Ticket::sign(zero_ttl, &key), Err(LanTicketError::InvalidTtl));

        let mut empty_field = payload;
        let expected_field = match field_idx {
            0 => {
                empty_field.endpoint_ticket = ws;
                "endpoint_ticket"
            }
            1 => {
                empty_field.world_id = ws;
                "world_id"
            }
            2 => {
                empty_field.app_id = ws;
                "app_id"
            }
            3 => {
                empty_field.instance_id = ws;
                "instance_id"
            }
            _ => {
                empty_field.hosting_shape = ws;
                "hosting_shape"
            }
        };
        prop_assert_eq!(
            Shape2Ticket::sign(empty_field, &key),
            Err(LanTicketError::EmptyField {
                field: expected_field
            })
        );
    }

    #[test]
    fn lan_game_directory_enforces_capacity_anti_hijack_anti_replay_and_expiry(
        host_seed in arb_bytes32(),
        mut attacker_seed in arb_bytes32(),
        cap in 0usize..6,
        ep_seed in arb_bytes32(),
        instance_count in 1usize..10,
        base_now in 1_000u64..100_000,
        ttl_ms in 500u64..5_000,
    ) {
        if attacker_seed == host_seed {
            attacker_seed[0] ^= 1;
        }
        let host_key = SigningKey::from_bytes(&host_seed);
        let attacker_key = SigningKey::from_bytes(&attacker_seed);

        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap.max(1));
        prop_assert!(dir.is_empty());

        let ep = make_endpoint_ticket(ep_seed, 4433);
        let mut last_now = base_now;
        for idx in 0..instance_count {
            let now_ms = base_now + u64::try_from(idx).unwrap() * 10;
            last_now = now_ms;
            let payload = Shape2TicketPayload {
                endpoint_ticket: ep.clone(),
                world_id: "world-alpha".to_owned(),
                app_id: "app-arena".to_owned(),
                instance_id: format!("inst-{idx}"),
                hosting_shape: "solo_lan".to_owned(),
                home_relay_urls: vec!["https://relay.example.com:3340".to_owned()],
                lan_addrs: vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4433)],
                facts_hash: [u8::try_from(idx).unwrap_or(0); 32],
                path_status: ConnectionPathKind::EncryptedRelay,
                issued_at_ms: now_ms,
                ttl_ms,
            };
            let ticket = Shape2Ticket::sign(payload, &host_key).unwrap();
            dir.upsert_ticket(ticket, format!("Game {idx}"), 1, 4, now_ms).unwrap();
            prop_assert!(dir.len() <= dir.max_entries());
            prop_assert_eq!(dir.list().len(), dir.len());
            prop_assert_eq!(dir.find_by_world("world-alpha").len(), dir.len());
            prop_assert_eq!(dir.find_by_app("app-arena").len(), dir.len());
        }

        // Check anti-hijack, anti-replay, and path upgrade on the most recent entry.
        let latest_id = format!("inst-{}", instance_count - 1);
        let existing_entry = dir.get("world-alpha", &latest_id).unwrap().clone();
        let existing_issued = existing_entry.ticket.issued_at_ms;
        let existing_expiry = existing_entry.ticket.expires_at_ms();

        // Different signer attempting to overwrite unexpired entry fails closed.
        let hijack_payload = Shape2TicketPayload {
            endpoint_ticket: ep.clone(),
            world_id: "world-alpha".to_owned(),
            app_id: "app-arena".to_owned(),
            instance_id: latest_id.clone(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: vec!["https://evil.example.com:3340".to_owned()],
            lan_addrs: Vec::new(),
            facts_hash: [9u8; 32],
            path_status: ConnectionPathKind::EncryptedRelay,
            issued_at_ms: existing_issued + 1,
            ttl_ms,
        };
        let hijack_ticket = Shape2Ticket::sign(hijack_payload, &attacker_key).unwrap();
        if hijack_ticket.signer_key != existing_entry.ticket.signer_key {
            prop_assert_eq!(
                dir.upsert_ticket(hijack_ticket, "Hijack", 1, 4, last_now + 1),
                Err(LanTicketError::SignerMismatch {
                    world_id: "world-alpha".to_owned(),
                    instance_id: latest_id.clone(),
                })
            );
        }

        // Same signer replaying an older issued_at_ms fails closed with StaleTicket.
        let stale_payload = Shape2TicketPayload {
            endpoint_ticket: ep,
            world_id: "world-alpha".to_owned(),
            app_id: "app-arena".to_owned(),
            instance_id: latest_id.clone(),
            hosting_shape: "solo_lan".to_owned(),
            home_relay_urls: Vec::new(),
            lan_addrs: Vec::new(),
            facts_hash: [3u8; 32],
            path_status: ConnectionPathKind::LanDirect,
            issued_at_ms: existing_issued - 1,
            ttl_ms: ttl_ms + 100,
        };
        let stale_ticket = Shape2Ticket::sign(stale_payload, &host_key).unwrap();
        prop_assert_eq!(
            dir.upsert_ticket(stale_ticket, "Stale", 1, 4, last_now + 1),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: existing_issued - 1,
                existing_issued_at_ms: existing_issued,
            })
        );

        // Live path upgrade before expiry succeeds without mutating the signed ticket.
        let upgrade_now = last_now + 2;
        if upgrade_now < existing_expiry {
            prop_assert!(dir.record_path_upgrade(
                "world-alpha",
                &latest_id,
                ConnectionPathKind::LanDirect,
                Some(3),
                Some("192.168.1.50:4433".to_owned()),
                upgrade_now,
            ));
            let updated = dir.get("world-alpha", &latest_id).unwrap();
            prop_assert_eq!(updated.observed_path, ConnectionPathKind::LanDirect);
            prop_assert_eq!(&updated.ticket, &existing_entry.ticket);
        }

        // Path upgrade at or after expiry fails closed and evicts the entry.
        prop_assert!(!dir.record_path_upgrade(
            "world-alpha",
            &latest_id,
            ConnectionPathKind::LanDirect,
            Some(1),
            None,
            existing_expiry,
        ));
        prop_assert!(dir.get("world-alpha", &latest_id).is_none());

        // Evicting well past all expiries drains the directory completely.
        let _ = dir.evict_expired(existing_expiry.saturating_add(10_000));
        prop_assert!(dir.is_empty());
    }
}
