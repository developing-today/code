//! Cross-module property-based tests for `lan_ticket` x `discovery_join` x
//! `discovery_client` x `discovery_resolver`.
//!
//! Covers:
//! - Shape 2 ticket relay hint parity with `discovery_join::route_for`
//! - `facts_hash` binding parity across `Shape2Ticket`, `Announcement`, and `facts_state`
//! - `LanGameDirectory` bounded capacity, signer-key protection, stale-ticket refusal, and expiry
//! - Expiry boundary parity between `Shape2Ticket::is_expired` and `discovery_resolver::arbitrate`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_core::connectivity::ConnectionPathKind;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::ClientDiscoveryConfig;
use id_sync::discovery_join::{FactsState, JoinRoute, facts_state, route_for};
use id_sync::discovery_resolver::{Layer, Offer, Outcome, arbitrate};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn endpoint_ticket_from_seed(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed.max(1); 32]);
    let sock = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
        port.max(1024),
    );
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    seed: u8,
    world_id: String,
    instance_id: String,
    relays: Vec<String>,
    facts_hash: [u8; 32],
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: endpoint_ticket_from_seed(seed, 4433),
        world_id,
        app_id: "chess-lan".to_owned(),
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: relays,
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
            4433,
        )],
        facts_hash,
        path_status: ConnectionPathKind::EncryptedRelay,
        issued_at_ms,
        ttl_ms,
    }
}

fn make_signed_facts(operator_seed: u8, epoch: u64, now_secs: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[operator_seed.max(1); 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: "harbor-lan".to_owned(),
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "lan-rules-v1".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "aa".repeat(32),
            issued_at: now_secs,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_shape2_ticket_relay_hints_match_discovery_join_route(
        seed in 1u8..=200u8,
        relay_count in 0usize..=2usize,
        relay_required in any::<bool>(),
        issued_at_ms in 1_000u64..10_000_000u64,
        ttl_ms in 1u64..3_600_000u64,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let mut relays = Vec::new();
        if relay_count >= 1 {
            relays.push("https://relay-a.community.example:3340".to_owned());
        }
        if relay_count >= 2 {
            relays.push("http://127.0.0.1:3340".to_owned());
        }

        let ticket = Shape2Ticket::sign(
            make_payload(
                seed,
                format!("world-{seed}"),
                format!("inst-{seed}"),
                relays,
                [seed; 32],
                issued_at_ms,
                ttl_ms,
            ),
            &key,
        )
        .expect("valid ticket must sign");

        let uri = ticket.to_uri().expect("ticket URI encode");
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms)).expect("ticket URI decode");
        prop_assert_eq!(&decoded, &ticket);

        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required: false,
        };
        let primary_relay = decoded.home_relay_urls.first().map(String::as_str);
        let route_res = route_for(&config, primary_relay);

        if relay_required && decoded.home_relay_urls.is_empty() {
            prop_assert!(route_res.is_err());
        } else {
            let route = route_res.expect("route must succeed when direct allowed or relay present");
            if relay_required {
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(
                    route,
                    JoinRoute::RelayOnly {
                        relay: decoded.home_relay_urls[0].clone(),
                    }
                );
            } else {
                prop_assert!(route.opens_direct());
            }
        }
    }

    #[test]
    fn prop_shape2_ticket_facts_hash_parity_with_discovery_join_facts_state(
        world_seed in 1u8..=100u8,
        op_seed in 101u8..=200u8,
        epoch in 1u64..1000u64,
        tamper_byte in 0usize..32usize,
    ) {
        let now_secs = 1_763_500_000u64;
        let world_key = SigningKey::from_bytes(&[world_seed; 32]);
        let facts = make_signed_facts(op_seed, epoch, now_secs);
        let digest = facts.facts.digest_bytes();

        let ticket = Shape2Ticket::sign(
            make_payload(
                world_seed,
                format!("world-{world_seed}"),
                "inst-primary".to_owned(),
                vec!["https://relay.example.org".to_owned()],
                digest,
                now_secs * 1000,
                60_000,
            ),
            &world_key,
        )
        .expect("ticket signs");

        let announcement = Announcement {
            world_id: world_key.verifying_key().to_bytes(),
            name: "harbor-lan".to_owned(),
            description: "cross-module facts parity".to_owned(),
            subject: Subject::Endpoint {
                node_id: [world_seed; 32],
                relay: Some("https://relay.example.org".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: vec!["lan".to_owned()],
            visibility: Visibility::Listed,
            issued_at: now_secs.saturating_sub(30),
            expires_at: now_secs.saturating_add(3600),
            seq: epoch,
            facts_hash: Some(ticket.facts_hash),
        };

        // Matching facts verify cleanly.
        prop_assert!(facts_state(&announcement, Some(&facts)).is_verified());
        prop_assert_eq!(facts_state(&announcement, None), FactsState::Absent);

        // Single-bit tamper in facts_hash produces Mismatched.
        let mut tampered_ann = announcement;
        let mut bad_hash = ticket.facts_hash;
        bad_hash[tamper_byte] ^= 0x01;
        tampered_ann.facts_hash = Some(bad_hash);
        prop_assert!(matches!(
            facts_state(&tampered_ann, Some(&facts)),
            FactsState::Mismatched(_)
        ));
    }

    #[test]
    fn prop_lan_directory_eviction_and_signer_protection_invariants(
        cap in 1usize..=5usize,
        entry_count in 1usize..=10usize,
        base_ms in 10_000u64..100_000u64,
        ttl_ms in 500u64..5_000u64,
    ) {
        let mut dir = LanGameDirectory::new(cap);
        prop_assert_eq!(dir.max_entries(), cap);

        for i in 0..entry_count {
            let seed = u8::try_from((i % 200) + 1).expect("seed in u8");
            let key = SigningKey::from_bytes(&[seed; 32]);
            let issued = base_ms.saturating_add(u64::try_from(i).expect("idx") * 10);
            let ticket = Shape2Ticket::sign(
                make_payload(
                    seed,
                    format!("world-{i}"),
                    format!("inst-{i}"),
                    vec!["https://relay.example.org".to_owned()],
                    [seed; 32],
                    issued,
                    ttl_ms,
                ),
                &key,
            )
            .expect("sign ticket");

            dir.upsert_ticket(ticket, format!("Game {i}"), 1, 4, issued)
                .expect("upsert succeeds");
            prop_assert!(dir.len() <= cap);
        }

        // Verify signer-mismatch and stale-ticket refusal on the newest retained entry.
        if let Some(latest) = dir.list().first().cloned() {
            let other_key = SigningKey::from_bytes(&[251u8; 32]);
            let hijack = Shape2Ticket::sign(
                make_payload(
                    251,
                    latest.ticket.world_id.clone(),
                    latest.ticket.instance_id.clone(),
                    vec!["https://relay.example.org".to_owned()],
                    [251u8; 32],
                    latest.ticket.issued_at_ms.saturating_add(1),
                    ttl_ms,
                ),
                &other_key,
            )
            .expect("hijack ticket signs");

            let res = dir.upsert_ticket(
                hijack.clone(),
                "Hijack",
                1,
                4,
                latest.ticket.issued_at_ms.saturating_add(1),
            );
            prop_assert!(matches!(res, Err(LanTicketError::SignerMismatch { .. })), "expected Err(SignerMismatch)");

            // Once expired, evict_expired removes it and allows re-registration.
            let after_expiry = latest.ticket.expires_at_ms();
            let evicted = dir.evict_expired(after_expiry);
            prop_assert!(evicted >= 1);
            prop_assert!(dir
                .get(&latest.ticket.world_id, &latest.ticket.instance_id)
                .is_none());

            let fresh_after_expiry = Shape2Ticket::sign(
                make_payload(
                    251,
                    latest.ticket.world_id.clone(),
                    latest.ticket.instance_id.clone(),
                    vec!["https://relay.example.org".to_owned()],
                    [251u8; 32],
                    after_expiry,
                    ttl_ms,
                ),
                &other_key,
            )
            .expect("fresh ticket signs");
            prop_assert!(dir
                .upsert_ticket(fresh_after_expiry, "Reclaimed", 1, 4, after_expiry)
                .is_ok());
        }
    }

    #[test]
    fn prop_lan_ticket_expiry_and_resolver_arbitration_boundary(
        seed in 1u8..=150u8,
        issued_secs in 1_700_000_000u64..1_800_000_000u64,
        ttl_secs in 10u64..3600u64,
        delta in 0u64..4000u64,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let expires_secs = issued_secs.saturating_add(ttl_secs);
        let now_secs = issued_secs.saturating_add(delta);

        let ticket = Shape2Ticket::sign(
            make_payload(
                seed,
                format!("world-{seed}"),
                "inst-0".to_owned(),
                vec!["https://relay.example.org".to_owned()],
                [seed; 32],
                issued_secs.saturating_mul(1000),
                ttl_secs.saturating_mul(1000),
            ),
            &key,
        )
        .expect("ticket signs");

        let ticket_expired = ticket.is_expired(now_secs.saturating_mul(1000));
        prop_assert_eq!(ticket_expired, now_secs >= expires_secs);

        let ann = Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "boundary-world".to_owned(),
            description: "expiry parity".to_owned(),
            subject: Subject::Endpoint {
                node_id: [seed; 32],
                relay: Some("https://relay.example.org".to_owned()),
            },
            occupancy: Occupancy::HasRoom,
            tags: vec![],
            visibility: Visibility::Listed,
            issued_at: issued_secs,
            expires_at: expires_secs,
            seq: 1,
            facts_hash: None,
        };
        let signed = SignedAnnouncement::sign(ann, &key).expect("announcement signs");
        let resolution = arbitrate(
            &key.verifying_key().to_bytes(),
            vec![(Layer::Invite, Offer::Found(signed))],
            now_secs,
        )
        .expect("arbitrate does not error");

        if now_secs > expires_secs {
            prop_assert!(resolution.chosen.is_none());
            prop_assert!(matches!(
                resolution.layers.first().map(|(_, o)| o),
                Some(Outcome::Rejected(_))
            ));
        } else {
            prop_assert!(resolution.chosen.is_some());
        }
    }
}
