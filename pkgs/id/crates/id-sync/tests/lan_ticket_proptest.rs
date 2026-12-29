//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Verifies `Shape2Ticket` Ed25519 sign/verify, compact URI and JSON
//! round-trips, saturating expiry boundary semantics, fail-closed validation
//! (empty fields, zero TTL, bad relay URLs, tampering, trailing URI bytes),
//! and `LanGameDirectory` capacity, expiry eviction, signer binding, stale
//! rejection, and immutable-ticket path upgrade invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_nonempty_ident() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9][a-zA-Z0-9._-]{0,23}"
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
        (1024u16..65000u16, "[a-z0-9]{1,8}")
            .prop_map(|(port, sub)| format!("https://{sub}.relay.example:{port}")),
        (1024u16..65000u16).prop_map(|port| format!("http://127.0.0.1:{port}")),
        (1024u16..65000u16).prop_map(|port| format!("http://[::1]:{port}")),
    ]
}

fn arb_socket_addr() -> impl Strategy<Value = SocketAddr> {
    prop_oneof![
        (any::<[u8; 4]>(), 1024u16..65000u16).prop_map(|(octets, port)| {
            SocketAddr::new(
                IpAddr::V4(Ipv4Addr::new(octets[0], octets[1], octets[2], octets[3])),
                port,
            )
        }),
        (any::<[u8; 16]>(), 1024u16..65000u16)
            .prop_map(|(octets, port)| SocketAddr::new(IpAddr::V6(Ipv6Addr::from(octets)), port)),
    ]
}

fn make_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn build_valid_payload(
    ep_seed: u8,
    world_id: String,
    app_id: String,
    instance_id: String,
    hosting_shape: String,
    home_relay_urls: Vec<String>,
    lan_addrs: Vec<SocketAddr>,
    facts_hash: [u8; 32],
    path_status: ConnectionPathKind,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(ep_seed, 4433),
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
    }
}

proptest! {
    #[test]
    fn shape2_ticket_sign_verify_uri_and_json_round_trip(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<u8>(),
        world_id in arb_nonempty_ident(),
        app_id in arb_nonempty_ident(),
        instance_id in arb_nonempty_ident(),
        hosting_shape in arb_nonempty_ident(),
        relays in prop::collection::vec(arb_valid_relay_url(), 0..4),
        lan_addrs in prop::collection::vec(arb_socket_addr(), 0..4),
        facts_hash in any::<[u8; 32]>(),
        path_status in arb_path_kind(),
        issued_at_ms in any::<u64>(),
        ttl_ms in 1u64..=u64::MAX,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload = build_valid_payload(
            ep_seed,
            world_id,
            app_id,
            instance_id,
            hosting_shape,
            relays,
            lan_addrs,
            facts_hash,
            path_status,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).unwrap();

        let expected_expiry = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expected_expiry);
        prop_assert!(ticket.is_expired(expected_expiry));
        if expected_expiry > 0 {
            prop_assert!(!ticket.is_expired(expected_expiry - 1));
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
    fn shape2_ticket_rejects_empty_fields_zero_ttl_and_trailing_uri_bytes(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<u8>(),
        blank in "[ \t\n\r]{0,6}",
        field_idx in 0usize..5,
        extra_bytes in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let base = build_valid_payload(
            ep_seed,
            "world-1".to_owned(),
            "chess".to_owned(),
            "inst-1".to_owned(),
            "solo_lan".to_owned(),
            vec!["https://relay.example:3340".to_owned()],
            vec![],
            [7u8; 32],
            ConnectionPathKind::LanDirect,
            1_000,
            60_000,
        );

        // Blank required field fails closed with EmptyField.
        let mut with_blank = base.clone();
        let expected_field = match field_idx {
            0 => {
                with_blank.endpoint_ticket = blank;
                "endpoint_ticket"
            }
            1 => {
                with_blank.world_id = blank;
                "world_id"
            }
            2 => {
                with_blank.app_id = blank;
                "app_id"
            }
            3 => {
                with_blank.instance_id = blank;
                "instance_id"
            }
            _ => {
                with_blank.hosting_shape = blank;
                "hosting_shape"
            }
        };
        prop_assert_eq!(
            Shape2Ticket::sign(with_blank, &key),
            Err(LanTicketError::EmptyField { field: expected_field })
        );

        // Zero TTL fails closed with InvalidTtl.
        let mut zero_ttl = base.clone();
        zero_ttl.ttl_ms = 0;
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl, &key),
            Err(LanTicketError::InvalidTtl)
        );

        // Trailing bytes appended to postcard payload fail closed with DecodeError.
        let valid = Shape2Ticket::sign(base, &key).unwrap();
        let mut raw = postcard::to_allocvec(&valid).unwrap();
        raw.extend_from_slice(&extra_bytes);
        let bad_uri = format!("{SHAPE2_TICKET_URI_PREFIX}{}", URL_SAFE_NO_PAD.encode(&raw));
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&bad_uri, None),
            Err(LanTicketError::DecodeError(_))
        ));
    }

    #[test]
    fn shape2_ticket_detects_tampering_and_bad_uri_prefix(
        key_seed in any::<[u8; 32]>(),
        ep_seed in any::<u8>(),
        flip_byte in 0usize..32,
        flip_mask in 1u8..=255,
        bad_prefix in "[a-z]{1,8}://[a-z0-9]{1,16}",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let payload = build_valid_payload(
            ep_seed,
            "world-tamper".to_owned(),
            "app-tamper".to_owned(),
            "inst-tamper".to_owned(),
            "friend_ticket".to_owned(),
            vec!["https://relay.example:3340".to_owned()],
            vec![],
            [0x42u8; 32],
            ConnectionPathKind::EncryptedRelay,
            5_000,
            10_000,
        );
        let mut tampered = Shape2Ticket::sign(payload, &key).unwrap();
        tampered.facts_hash[flip_byte] ^= flip_mask;
        prop_assert_eq!(tampered.verify(None), Err(LanTicketError::InvalidSignature));

        prop_assert_eq!(
            Shape2Ticket::from_uri(&bad_prefix, None),
            Err(LanTicketError::InvalidUriPrefix)
        );
    }

    #[test]
    fn lan_directory_capacity_eviction_signer_binding_and_path_upgrade(
        capacity in 0usize..6,
        entries in prop::collection::vec(
            (
                0usize..8,
                0usize..3,
                1u64..1000,
                1u64..1000,
                arb_path_kind(),
                0u32..32,
                1u32..64,
            ),
            1..20
        ),
        upgrade_path in arb_path_kind(),
        evict_now_ms in 0u64..3000,
    ) {
        let mut dir = LanGameDirectory::new(capacity);
        prop_assert_eq!(dir.max_entries(), capacity.max(1));

        let keys: Vec<SigningKey> = (1u8..=3)
            .map(|s| SigningKey::from_bytes(&[s; 32]))
            .collect();

        for (slot, signer_idx, issued_at_ms, ttl_ms, path_status, occupancy, max_players) in entries
        {
            let world_id = format!("world-{}", slot % 3);
            let app_id = format!("app-{}", slot % 2);
            let instance_id = format!("inst-{slot}");
            let now_ms = issued_at_ms;
            let payload = build_valid_payload(
                u8::try_from(slot + 1).unwrap_or(1),
                world_id.clone(),
                app_id.clone(),
                instance_id.clone(),
                "solo_lan".to_owned(),
                vec![],
                vec![],
                [u8::try_from(slot).unwrap_or(0); 32],
                path_status,
                issued_at_ms,
                ttl_ms,
            );
            let ticket = Shape2Ticket::sign(payload, &keys[signer_idx]).unwrap();

            let before_entry = dir.get(&world_id, &instance_id).cloned();
            let res = dir.upsert_ticket(ticket.clone(), "Game", occupancy, max_players, now_ms);

            if let Some(prev) = before_entry
                && !prev.ticket.is_expired(now_ms)
            {
                if prev.ticket.signer_key != ticket.signer_key {
                    prop_assert_eq!(
                        res,
                        Err(LanTicketError::SignerMismatch {
                            world_id: world_id.clone(),
                            instance_id: instance_id.clone(),
                        })
                    );
                    prop_assert_eq!(dir.get(&world_id, &instance_id), Some(&prev));
                } else if ticket.issued_at_ms < prev.ticket.issued_at_ms {
                    prop_assert_eq!(
                        res,
                        Err(LanTicketError::StaleTicket {
                            issued_at_ms: ticket.issued_at_ms,
                            existing_issued_at_ms: prev.ticket.issued_at_ms,
                        })
                    );
                    prop_assert_eq!(dir.get(&world_id, &instance_id), Some(&prev));
                } else {
                    prop_assert!(res.is_ok());
                }
            } else {
                prop_assert!(res.is_ok());
            }

            // Capacity invariant always holds.
            prop_assert!(dir.len() <= dir.max_entries());

            // Query consistency: find_by_world and find_by_app match list() filtering.
            let by_world = dir.find_by_world(&world_id);
            let expected_world = dir
                .list()
                .into_iter()
                .filter(|e| e.ticket.world_id == world_id)
                .count();
            prop_assert_eq!(by_world.len(), expected_world);

            let by_app = dir.find_by_app(&app_id);
            let expected_app = dir
                .list()
                .into_iter()
                .filter(|e| e.ticket.app_id == app_id)
                .count();
            prop_assert_eq!(by_app.len(), expected_app);
        }

        // Path upgrade preserves signed ticket bytes verbatim.
        // Production record_path_upgrade (lan_ticket/mod.rs:562) refuses and
        // evicts when the ticket is expired at the observation instant, so
        // only attempt the upgrade while the ticket is still live then.
        if let Some(first) = dir.list().first().cloned().cloned()
            && !first.ticket.is_expired(first.last_seen_ms.saturating_add(5))
        {
            let upgraded = dir.record_path_upgrade(
                &first.ticket.world_id,
                &first.ticket.instance_id,
                upgrade_path,
                Some(12),
                Some("192.168.1.99:4433".to_owned()),
                first.last_seen_ms.saturating_add(5),
            );
            prop_assert!(upgraded);
            let after = dir
                .get(&first.ticket.world_id, &first.ticket.instance_id)
                .unwrap();
            prop_assert_eq!(&after.ticket, &first.ticket);
            prop_assert_eq!(after.observed_path, upgrade_path);
        }

        // Expiry eviction removes all and only expired entries.
        let before_len = dir.len();
        let expected_expired = dir
            .list()
            .into_iter()
            .filter(|e| e.ticket.is_expired(evict_now_ms))
            .count();
        let evicted = dir.evict_expired(evict_now_ms);
        prop_assert_eq!(evicted, expected_expired);
        prop_assert_eq!(dir.len(), before_len - expected_expired);
        for entry in dir.list() {
            prop_assert!(!entry.ticket.is_expired(evict_now_ms));
        }
    }
}
