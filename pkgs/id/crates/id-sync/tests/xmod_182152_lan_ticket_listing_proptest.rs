//! Property-based invariants for [`id_sync::lan_ticket`] and [`id_sync::listing`]
//! (`#18855`, `#4406`, `#20785`).
//!
//! Covers:
//! - `Shape2Ticket` canonical Ed25519 signing, compact URI and JSON round-trips,
//!   saturating expiry boundaries, tamper rejection, and input validation.
//! - `LanGameDirectory` bounded capacity, monotonic issuance timestamps,
//!   signer-binding protection for unexpired entries, and expiry eviction.
//! - `verify_listing` visibility enforcement (`Listed` vs `Unlisted` across
//!   `Registry` and `Direct` sources), subject classification (`World` vs `App`),
//!   facts-binding refusal codes, and announcement expiry boundaries.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::announcement::{
    Announcement, MAX_LIFETIME_SECONDS, Occupancy, SignedAnnouncement, Subject, Visibility,
};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket, Shape2TicketPayload,
    endpoint_ticket_for_addr,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn sample_endpoint_ticket(seed: u8, port: u16) -> String {
    let secret = SecretKey::from_bytes(&[seed; 32]);
    let sock = SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(192, 168, 1, seed.max(1))),
        port.max(1024),
    );
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    endpoint_ticket_for_addr(addr)
}

fn make_payload(
    seed: u8,
    world_suffix: u16,
    instance_suffix: u16,
    facts_hash: [u8; 32],
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: sample_endpoint_ticket(seed, 4000u16.saturating_add(seed.into())),
        world_id: format!("world-{world_suffix}"),
        app_id: format!("app-{}", seed % 8),
        instance_id: format!("inst-{instance_suffix}"),
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec![
            "https://relay.community.example:3340".to_owned(),
            "http://127.0.0.1:3340".to_owned(),
        ],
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

fn make_announcement(
    key: &SigningKey,
    subject: Subject,
    visibility: Visibility,
    issued_at: u64,
    lifetime: u64,
    facts_hash: Option<[u8; 32]>,
) -> SignedAnnouncement {
    let ann = Announcement {
        world_id: key.verifying_key().to_bytes(),
        name: "Test World".to_owned(),
        description: "Property test listing".to_owned(),
        subject,
        occupancy: Occupancy::HasRoom,
        tags: vec!["lan".to_owned()],
        visibility,
        issued_at,
        expires_at: issued_at.saturating_add(lifetime),
        seq: 1,
        facts_hash,
    };
    SignedAnnouncement::sign(key, ann).expect("valid announcement signs")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn shape2_ticket_uri_json_round_trip_and_expiry_boundary(
        seed in 1u8..=250u8,
        world_suffix in any::<u16>(),
        instance_suffix in any::<u16>(),
        facts_hash in any::<[u8; 32]>(),
        issued_at_ms in 0u64..=(u64::MAX - 10_000_000),
        ttl_ms in 1u64..=5_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let payload = make_payload(
            seed,
            world_suffix,
            instance_suffix,
            facts_hash,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).expect("valid ticket signs");

        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(!ticket.is_expired(expires.saturating_sub(1)));
        prop_assert!(ticket.is_expired(expires));

        // Compact URI round-trip and verification at issuance time.
        let uri = ticket.to_uri().expect("ticket encodes to URI");
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms))
            .expect("URI decodes and verifies");
        prop_assert_eq!(&decoded, &ticket);

        // JSON round-trip preserves exact fields and signature validity.
        let json = serde_json::to_string(&ticket).expect("ticket serializes to JSON");
        let from_json: Shape2Ticket = serde_json::from_str(&json).expect("ticket parses from JSON");
        prop_assert_eq!(&from_json, &ticket);
        prop_assert!(from_json.verify(Some(issued_at_ms)).is_ok());

        // Exact expiry boundary fails closed with Expired.
        prop_assert_eq!(
            ticket.verify(Some(expires)),
            Err(LanTicketError::Expired {
                now_ms: expires,
                expires_at_ms: expires,
            })
        );
    }

    #[test]
    fn shape2_ticket_tampering_and_invalid_inputs_fail_closed(
        seed in 1u8..=250u8,
        facts_hash in any::<[u8; 32]>(),
        byte_idx in 0usize..32usize,
        sig_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);

        // Zero TTL is rejected at sign time.
        let zero_ttl = make_payload(seed, 1, 1, facts_hash, 1_000, 0);
        prop_assert_eq!(
            Shape2Ticket::sign(zero_ttl, &key),
            Err(LanTicketError::InvalidTtl)
        );

        // Whitespace-only required field is rejected at sign time.
        let mut empty_world = make_payload(seed, 1, 1, facts_hash, 1_000, 5_000);
        empty_world.world_id = "   ".to_owned();
        prop_assert_eq!(
            Shape2Ticket::sign(empty_world, &key),
            Err(LanTicketError::EmptyField { field: "world_id" })
        );

        let ticket = Shape2Ticket::sign(
            make_payload(seed, 1, 1, facts_hash, 1_000, 5_000),
            &key,
        )
        .expect("valid ticket signs");

        // Tampering with facts_hash invalidates signature.
        let mut bad_hash = ticket.clone();
        bad_hash.facts_hash[byte_idx] ^= flip_mask;
        prop_assert_eq!(bad_hash.verify(None), Err(LanTicketError::InvalidSignature));

        // Tampering with signature bytes invalidates signature.
        let mut bad_sig = ticket.clone();
        bad_sig.signature[sig_idx] ^= flip_mask;
        prop_assert_eq!(bad_sig.verify(None), Err(LanTicketError::InvalidSignature));

        // Wrong URI prefix fails closed.
        let uri = ticket.to_uri().expect("URI encodes");
        let bad_uri = uri.replacen(SHAPE2_TICKET_URI_PREFIX, "https://example.invalid/", 1);
        prop_assert_eq!(
            Shape2Ticket::from_uri(&bad_uri, None),
            Err(LanTicketError::InvalidUriPrefix)
        );
    }

    #[test]
    fn lan_game_directory_capacity_monotonicity_and_signer_binding(
        cap in 1usize..=8usize,
        entry_count in 1usize..=16usize,
        seed_a in 1u8..=120u8,
        seed_b in 121u8..=240u8,
        base_time in 10_000u64..=100_000u64,
    ) {
        let key_a = SigningKey::from_bytes(&[seed_a; 32]);
        let key_b = SigningKey::from_bytes(&[seed_b; 32]);
        let mut dir = LanGameDirectory::new(cap);

        for idx in 0..entry_count {
            let suffix = u16::try_from(idx).unwrap_or(u16::MAX);
            let issued = base_time.saturating_add(u64::from(suffix));
            let ticket = Shape2Ticket::sign(
                make_payload(seed_a, suffix, suffix, [seed_a; 32], issued, 60_000),
                &key_a,
            )
            .expect("valid ticket signs");
            dir.upsert_ticket(ticket, format!("Game {idx}"), 1, 4, issued)
                .expect("fresh entry upserts");
            prop_assert!(dir.len() <= dir.max_entries());
        }

        // Verify signer binding & monotonic issuance on an active entry.
        let active_world = "world-active".to_owned();
        let active_inst = "inst-active".to_owned();
        let mut p1 = make_payload(seed_a, 999, 999, [seed_a; 32], base_time + 1_000, 50_000);
        p1.world_id.clone_from(&active_world);
        p1.instance_id.clone_from(&active_inst);
        let t1 = Shape2Ticket::sign(p1, &key_a).expect("t1 signs");
        dir.upsert_ticket(t1, "Active", 2, 8, base_time + 1_000)
            .expect("t1 upserts");

        // Stale ticket (older issued_at_ms) is rejected.
        let mut p_stale = make_payload(seed_a, 999, 999, [seed_a; 32], base_time + 500, 50_000);
        p_stale.world_id.clone_from(&active_world);
        p_stale.instance_id.clone_from(&active_inst);
        let t_stale = Shape2Ticket::sign(p_stale, &key_a).expect("stale signs");
        prop_assert_eq!(
            dir.upsert_ticket(t_stale, "Active", 2, 8, base_time + 1_000),
            Err(LanTicketError::StaleTicket {
                issued_at_ms: base_time + 500,
                existing_issued_at_ms: base_time + 1_000,
            })
        );

        // Different signer for the same unexpired (world_id, instance_id) is rejected.
        let mut p_other = make_payload(seed_b, 999, 999, [seed_b; 32], base_time + 2_000, 50_000);
        p_other.world_id.clone_from(&active_world);
        p_other.instance_id.clone_from(&active_inst);
        let t_other = Shape2Ticket::sign(p_other, &key_b).expect("other signs");
        prop_assert_eq!(
            dir.upsert_ticket(t_other, "Hijack", 2, 8, base_time + 2_000),
            Err(LanTicketError::SignerMismatch {
                world_id: active_world,
                instance_id: active_inst,
            })
        );

        // Evicting far in the future clears every entry.
        let evicted = dir.evict_expired(base_time + 10_000_000);
        prop_assert!(evicted > 0);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn listing_verify_visibility_subject_and_facts_binding_invariants(
        seed in 1u8..=250u8,
        node_or_hash in any::<[u8; 32]>(),
        facts_hash in any::<[u8; 32]>(),
        issued_at in 1_000u64..=10_000_000u64,
        lifetime in 1u64..=MAX_LIFETIME_SECONDS,
        is_listed in any::<bool>(),
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let visibility = if is_listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };

        // 1. World announcement without facts_hash.
        let world_ann = make_announcement(
            &key,
            Subject::Endpoint {
                node_id: node_or_hash,
                relay: None,
            },
            visibility,
            issued_at,
            lifetime,
            None,
        );

        // Direct lookup always succeeds for valid unexpired world announcements.
        let direct = verify_listing(&world_ann, None, ListingSource::Direct, issued_at)
            .expect("direct world listing verifies");
        prop_assert_eq!(direct.world_id(), key.verifying_key().to_bytes());
        prop_assert_eq!(direct.subject, ListingSubject::World { node_id: node_or_hash });
        prop_assert_eq!(direct.facts.clone(), ListingFacts::Unbound);
        prop_assert!(direct.operator().is_none());

        // Registry lookup accepts Listed and refuses Unlisted.
        let registry_res = verify_listing(&world_ann, None, ListingSource::Registry, issued_at);
        if is_listed {
            prop_assert!(registry_res.is_ok());
        } else {
            let err = registry_res.expect_err("unlisted must be refused in registry");
            prop_assert_eq!(err.code(), "listing.unlisted_in_registry");
            prop_assert_eq!(err, ListingRefusal::UnlistedInRegistry);
        }

        // Exact expiry boundary fails closed with Announcement refusal.
        let expired_at = issued_at.saturating_add(lifetime);
        let expired_err = verify_listing(&world_ann, None, ListingSource::Direct, expired_at)
            .expect_err("expired announcement must be refused");
        prop_assert_eq!(expired_err.code(), "listing.announcement");

        // 2. World announcement binding a facts_hash with no supplied facts -> FactsMissing.
        let bound_world = make_announcement(
            &key,
            Subject::Endpoint {
                node_id: node_or_hash,
                relay: None,
            },
            Visibility::Listed,
            issued_at,
            lifetime,
            Some(facts_hash),
        );
        let missing_err = verify_listing(&bound_world, None, ListingSource::Registry, issued_at)
            .expect_err("missing bound facts must be refused");
        prop_assert_eq!(missing_err.code(), "listing.facts_missing");
        prop_assert_eq!(missing_err, ListingRefusal::FactsMissing);

        // 3. App announcement: unbound succeeds, bound facts_hash fails with FactsOnApp.
        let app_unbound = make_announcement(
            &key,
            Subject::Program {
                content_hash: node_or_hash,
            },
            Visibility::Listed,
            issued_at,
            lifetime,
            None,
        );
        let app_listing = verify_listing(&app_unbound, None, ListingSource::Registry, issued_at)
            .expect("unbound app listing verifies");
        prop_assert_eq!(
            app_listing.subject,
            ListingSubject::App {
                content_hash: node_or_hash,
            }
        );

        let app_with_facts = make_announcement(
            &key,
            Subject::Program {
                content_hash: node_or_hash,
            },
            Visibility::Listed,
            issued_at,
            lifetime,
            Some(facts_hash),
        );
        let app_err = verify_listing(&app_with_facts, None, ListingSource::Registry, issued_at)
            .expect_err("app binding facts must be refused");
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");
        prop_assert_eq!(app_err, ListingRefusal::FactsOnApp);
    }
}
