//! Property-based tests for `id_sync::lan_ticket`.
//!
//! Covers `Shape2Ticket` fail-closed signing, `canonical_signing_bytes`
//! domain-separated determinism, `verify` expiry/tamper checks, `to_uri` /
//! `from_uri` and JSON round-trips, `u64::MAX` expiry saturation, and
//! `LanGameDirectory` capacity eviction, signer-pinning (`SignerMismatch`),
//! anti-rollback (`StaleTicket`), indexing (`find_by_world`, `find_by_app`),
//! `evict_expired`, and fail-closed `record_path_upgrade`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::lan_ticket::{
    DEFAULT_LAN_DIRECTORY_CAPACITY, LanGameDirectory, LanTicketError, SHAPE2_TICKET_DOMAIN,
    SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn make_endpoint_ticket(seed: &[u8; 32], octet: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, octet)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    ep_seed: &[u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    facts_hash: [u8; 32],
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(ep_seed, 50, 4433),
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
    fn shape2_ticket_sign_verify_uri_and_json_roundtrip(
        signer_seed in arb_bytes32(),
        ep_seed in arb_bytes32(),
        facts_hash in arb_bytes32(),
        world_id in "[a-z][a-z0-9-]{0,12}",
        app_id in "[a-z][a-z0-9-]{0,10}",
        instance_id in "[a-z][a-z0-9-]{0,10}",
        issued_at_ms in 0u64..1_000_000_000u64,
        ttl_ms in 1u64..10_000_000u64,
        probe_step in 0u64..10_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let payload = make_payload(
            &ep_seed,
            world_id,
            app_id,
            instance_id,
            facts_hash,
            issued_at_ms,
            ttl_ms,
        );

        let ticket = match Shape2Ticket::sign(payload, &key) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };

        // Canonical signing bytes are deterministic and domain-prefixed.
        let canonical_a = ticket.canonical_signing_bytes();
        let canonical_b = ticket.canonical_signing_bytes();
        prop_assert_eq!(&canonical_a, &canonical_b);
        prop_assert!(canonical_a.starts_with(SHAPE2_TICKET_DOMAIN));

        // Expiry boundary checks.
        let expires_at = issued_at_ms.saturating_add(ttl_ms);
        prop_assert_eq!(ticket.expires_at_ms(), expires_at);
        let live_now = issued_at_ms.saturating_add(probe_step % ttl_ms);
        prop_assert!(!ticket.is_expired(live_now));
        prop_assert!(ticket.is_expired(expires_at));

        let parsed_ep = match ticket.verify(Some(live_now)) {
            Ok(ep) => ep,
            Err(err) => {
                prop_assert!(false, "verify at live_now failed: {err}");
                return Ok(());
            }
        };
        let ep_text = parsed_ep.to_string();
        prop_assert_eq!(&ep_text, &ticket.endpoint_ticket);
        prop_assert_eq!(
            ticket.verify(Some(expires_at)),
            Err(LanTicketError::Expired {
                now_ms: expires_at,
                expires_at_ms: expires_at,
            })
        );

        // Compact URI round-trip preserves exact ticket and enforces expiry.
        let uri = match ticket.to_uri() {
            Ok(u) => u,
            Err(err) => {
                prop_assert!(false, "to_uri failed: {err}");
                return Ok(());
            }
        };
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        prop_assert_eq!(Shape2Ticket::from_uri(&uri, Some(live_now)), Ok(ticket.clone()));
        prop_assert_eq!(
            Shape2Ticket::from_uri(&uri, Some(expires_at)),
            Err(LanTicketError::Expired {
                now_ms: expires_at,
                expires_at_ms: expires_at,
            })
        );

        // JSON round-trip preserves exact ticket fields and signature bytes.
        let json = match serde_json::to_string(&ticket) {
            Ok(s) => s,
            Err(err) => {
                prop_assert!(false, "serde_json::to_string failed: {err}");
                return Ok(());
            }
        };
        let decoded_json: Shape2Ticket = match serde_json::from_str(&json) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "serde_json::from_str failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded_json, ticket);
    }

    #[test]
    fn shape2_ticket_rejects_tampered_signature_bad_ttl_empty_fields_and_bad_uri(
        signer_seed in arb_bytes32(),
        ep_seed in arb_bytes32(),
        facts_hash in arb_bytes32(),
        sig_index in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);

        // Zero TTL rejected fail-closed.
        let zero_ttl = make_payload(&ep_seed, "w1".to_owned(), "a1".to_owned(), "i1".to_owned(), facts_hash, 100, 0);
        prop_assert_eq!(Shape2Ticket::sign(zero_ttl, &key), Err(LanTicketError::InvalidTtl));

        // Empty world_id rejected fail-closed.
        let empty_world = make_payload(&ep_seed, "   ".to_owned(), "a1".to_owned(), "i1".to_owned(), facts_hash, 100, 1000);
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );

        // Invalid endpoint ticket rejected fail-closed.
        let mut bad_ep = make_payload(&ep_seed, "w1".to_owned(), "a1".to_owned(), "i1".to_owned(), facts_hash, 100, 1000);
        bad_ep.endpoint_ticket = "not-a-valid-endpoint-ticket".to_owned();
        prop_assert!(matches!(
            Shape2Ticket::sign(bad_ep, &key),
            Err(LanTicketError::InvalidEndpointTicket(_))
        ));

        // Flipping any signature byte fails verify with InvalidSignature.
        let valid_payload = make_payload(&ep_seed, "w1".to_owned(), "a1".to_owned(), "i1".to_owned(), facts_hash, 100, 1000);
        let mut ticket = match Shape2Ticket::sign(valid_payload, &key) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "sign failed: {err}");
                return Ok(());
            }
        };
        ticket.signature[sig_index] ^= 0xFF;
        prop_assert_eq!(ticket.verify(None), Err(LanTicketError::InvalidSignature));

        // Bad URI prefix and corrupt base64 fail closed.
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://example.invalid/ticket", None),
            Err(LanTicketError::InvalidUriPrefix)
        );
        let corrupt_uri = format!("{SHAPE2_TICKET_URI_PREFIX}!!!not-base64!!!");
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&corrupt_uri, None),
            Err(LanTicketError::DecodeError(_))
        ));
    }

    #[test]
    fn lan_game_directory_enforces_signer_pinning_anti_rollback_capacity_and_expiry(
        seed_a in arb_bytes32(),
        seed_b in arb_bytes32(),
        ep_seed in arb_bytes32(),
        facts_hash in arb_bytes32(),
        issued_ms in 1_000u64..100_000u64,
        ttl_ms in 5_000u64..100_000u64,
        cap in 1usize..5usize,
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let key_b = SigningKey::from_bytes(&seed_b);

        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);
        prop_assert!(dir.is_empty());

        let t1 = match Shape2Ticket::sign(
            make_payload(&ep_seed, "w-main".to_owned(), "app-x".to_owned(), "inst-0".to_owned(), facts_hash, issued_ms, ttl_ms),
            &key_a,
        ) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "sign t1 failed: {err}");
                return Ok(());
            }
        };

        prop_assert_eq!(dir.upsert_ticket(t1.clone(), "Room 0", 1, 4, issued_ms + 10), Ok(()));
        prop_assert_eq!(dir.len(), 1);
        prop_assert!(dir.get("w-main", "inst-0").is_some());
        prop_assert_eq!(dir.find_by_world("w-main").len(), 1);
        prop_assert_eq!(dir.find_by_app("app-x").len(), 1);

        // Different signer cannot overwrite an unexpired (world_id, instance_id).
        if key_a.verifying_key() != key_b.verifying_key() {
            let hijacker = match Shape2Ticket::sign(
                make_payload(&ep_seed, "w-main".to_owned(), "app-x".to_owned(), "inst-0".to_owned(), facts_hash, issued_ms + 20, ttl_ms),
                &key_b,
            ) {
                Ok(t) => t,
                Err(err) => {
                    prop_assert!(false, "sign hijacker failed: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(
                dir.upsert_ticket(hijacker, "Hijack", 1, 4, issued_ms + 25),
                Err(LanTicketError::SignerMismatch {
                    world_id: "w-main".to_owned(),
                    instance_id: "inst-0".to_owned(),
                })
            );
        }

        // Older issued_at_ms from same signer is rejected as StaleTicket.
        let older = match Shape2Ticket::sign(
            make_payload(&ep_seed, "w-main".to_owned(), "app-x".to_owned(), "inst-0".to_owned(), facts_hash, issued_ms - 1, ttl_ms + 100),
            &key_a,
        ) {
            Ok(t) => t,
            Err(err) => {
                prop_assert!(false, "sign older failed: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(
            dir.upsert_ticket(older, "Stale", 1, 4, issued_ms + 25),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: issued_ms - 1,
                existing_issued_at_ms: issued_ms,
            })
        );

        // Live path upgrade succeeds and updates last_seen_ms.
        prop_assert!(dir.record_path_upgrade(
            "w-main",
            "inst-0",
            ConnectionPathKind::EncryptedRelay,
            Some(12),
            None,
            issued_ms + 30,
        ));
        prop_assert_eq!(
            dir.get("w-main", "inst-0").map(|e| e.last_seen_ms),
            Some(issued_ms + 30)
        );

        // Expired path upgrade fails closed and evicts the entry.
        let expired_now = t1.expires_at_ms();
        prop_assert!(!dir.record_path_upgrade(
            "w-main",
            "inst-0",
            ConnectionPathKind::EncryptedRelay,
            Some(12),
            None,
            expired_now,
        ));
        prop_assert!(dir.get("w-main", "inst-0").is_none());
        prop_assert!(dir.is_empty());

        // Inserting more than cap distinct entries never exceeds max_entries().
        for idx in 0..(cap + 3) {
            let inst = format!("inst-{idx}");
            let tk = match Shape2Ticket::sign(
                make_payload(&ep_seed, "w-cap".to_owned(), "app-c".to_owned(), inst, facts_hash, issued_ms, ttl_ms),
                &key_a,
            ) {
                Ok(t) => t,
                Err(err) => {
                    prop_assert!(false, "sign cap ticket failed: {err}");
                    return Ok(());
                }
            };
            let seen_at = issued_ms + u64::try_from(idx).unwrap_or(0) + 1;
            prop_assert_eq!(dir.upsert_ticket(tk, "Room", 1, 4, seen_at), Ok(()));
            prop_assert!(dir.len() <= cap);
        }
        prop_assert_eq!(dir.list().len(), dir.len());
        let evicted = dir.evict_expired(issued_ms.saturating_add(ttl_ms));
        prop_assert_eq!(evicted, cap);
        prop_assert!(dir.is_empty());
    }
}

#[test]
fn shape2_ticket_u64_max_expiry_saturates_and_default_capacity_matches_const() {
    let key = SigningKey::from_bytes(&[3u8; 32]);
    let ep_seed = [4u8; 32];
    let payload = make_payload(
        &ep_seed,
        "w-sat".to_owned(),
        "app-sat".to_owned(),
        "inst-sat".to_owned(),
        [9u8; 32],
        u64::MAX - 10,
        u64::MAX,
    );
    let ticket = match Shape2Ticket::sign(payload, &key) {
        Ok(t) => t,
        Err(err) => {
            assert!(false, "sign saturated payload failed: {err}");
            return;
        }
    };
    assert_eq!(ticket.expires_at_ms(), u64::MAX);
    assert!(!ticket.is_expired(u64::MAX - 1));
    assert!(ticket.is_expired(u64::MAX));

    let dir = LanGameDirectory::default();
    assert_eq!(dir.max_entries(), DEFAULT_LAN_DIRECTORY_CAPACITY);
}
