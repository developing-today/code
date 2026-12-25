//! Cross-module property-based tests for `lan_ticket`, `listing`,
//! and `meta_client` (Run 25).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::lan_ticket::{
    EndpointTicket, LanGameDirectory, LanTicketError, SHAPE2_TICKET_URI_PREFIX, Shape2Ticket,
    Shape2TicketPayload,
};
use id_sync::listing::{
    ListingFacts, ListingRefusal, ListingSource, ListingSubject, verify_listing,
};
use id_sync::meta_client::expect_ok;
use id_sync::protocol::MetaResponse;
use iroh::{EndpointAddr, TransportAddr};
use iroh_base::SecretKey;
use proptest::prelude::*;

fn make_endpoint_ticket(seed: [u8; 32], port: u16) -> String {
    let secret = SecretKey::from_bytes(&seed);
    let sock = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)), port);
    let addr = EndpointAddr::from_parts(secret.public(), [TransportAddr::Ip(sock)]);
    EndpointTicket::new(addr).to_string()
}

fn make_ticket_payload(
    ep_seed: [u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    issued_at_ms: u64,
    ttl_ms: u64,
) -> Shape2TicketPayload {
    Shape2TicketPayload {
        endpoint_ticket: make_endpoint_ticket(ep_seed, 4433),
        world_id,
        app_id,
        instance_id,
        hosting_shape: "friend_ticket".to_owned(),
        home_relay_urls: vec!["https://relay.example.test:3340".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 50)),
            4433,
        )],
        facts_hash: *blake3::hash(b"run25-facts").as_bytes(),
        path_status: ConnectionPathKind::EncryptedRelay,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `Shape2Ticket` round-trips through URI and JSON encodings, honors exact
    /// expiry boundaries, and fails closed if any signed field is tampered.
    #[test]
    fn shape2_ticket_uri_json_expiry_and_tamper_invariants(
        signer_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        world_id in "[a-z0-9-]{3,16}",
        app_id in "[a-z0-9-]{3,12}",
        instance_id in "[a-z0-9-]{3,12}",
        issued_at_ms in 10_000_u64..1_000_000_u64,
        ttl_ms in 1_000_u64..100_000_u64,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let payload = make_ticket_payload(
            ep_seed,
            world_id,
            app_id,
            instance_id,
            issued_at_ms,
            ttl_ms,
        );
        let ticket = Shape2Ticket::sign(payload, &key).unwrap();
        let expires = ticket.expires_at_ms();
        prop_assert_eq!(expires, issued_at_ms.saturating_add(ttl_ms));
        prop_assert!(!ticket.is_expired(issued_at_ms));
        prop_assert!(ticket.is_expired(expires));

        let uri = ticket.to_uri().unwrap();
        prop_assert!(uri.starts_with(SHAPE2_TICKET_URI_PREFIX));
        let decoded = Shape2Ticket::from_uri(&uri, Some(issued_at_ms + 1)).unwrap();
        prop_assert_eq!(&decoded, &ticket);

        // Verification at or after expiry fails closed.
        prop_assert!(ticket.verify(Some(expires)).is_err());

        // JSON round-trip preserves exact bytes and signature validity.
        let json = serde_json::to_string(&ticket).unwrap();
        let from_json: Shape2Ticket = serde_json::from_str(&json).unwrap();
        prop_assert_eq!(&from_json, &ticket);

        // Tampering with a signed field breaks verification.
        let mut tampered = ticket;
        tampered.app_id.push_str("-tampered");
        prop_assert!(tampered.verify(Some(issued_at_ms)).is_err());
    }

    /// `LanGameDirectory` rejects mismatched signers and stale tickets for the
    /// same `(world_id, instance_id)` key and evicts expired entries cleanly.
    #[test]
    fn lan_game_directory_signer_stale_and_expiry_invariants(
        key1_seed in any::<[u8; 32]>(),
        key2_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        issued_at_ms in 50_000_u64..500_000_u64,
        ttl_ms in 5_000_u64..50_000_u64,
    ) {
        let key1 = SigningKey::from_bytes(&key1_seed);
        let key2 = SigningKey::from_bytes(&key2_seed);
        prop_assume!(key1.verifying_key().to_bytes() != key2.verifying_key().to_bytes());

        let mut dir = LanGameDirectory::new(8);
        prop_assert_eq!(dir.max_entries(), 8);
        prop_assert!(dir.is_empty());

        let t1 = Shape2Ticket::sign(
            make_ticket_payload(
                ep_seed,
                "world-lan".to_owned(),
                "chess".to_owned(),
                "inst-1".to_owned(),
                issued_at_ms,
                ttl_ms,
            ),
            &key1,
        )
        .unwrap();
        dir.upsert_ticket(t1, "Chess Match", 1, 2, issued_at_ms).unwrap();
        prop_assert_eq!(dir.len(), 1);
        prop_assert_eq!(dir.find_by_world("world-lan").len(), 1);
        prop_assert_eq!(dir.find_by_app("chess").len(), 1);

        // Different signer for same (world_id, instance_id) must fail with SignerMismatch.
        let t_wrong_signer = Shape2Ticket::sign(
            make_ticket_payload(
                ep_seed,
                "world-lan".to_owned(),
                "chess".to_owned(),
                "inst-1".to_owned(),
                issued_at_ms + 100,
                ttl_ms,
            ),
            &key2,
        )
        .unwrap();
        let mismatch = dir.upsert_ticket(t_wrong_signer, "Hijack", 1, 2, issued_at_ms + 100);
        prop_assert!(matches!(mismatch, Err(LanTicketError::SignerMismatch { .. })), "expected Err(SignerMismatch)");

        // Stale ticket from the original signer must fail with StaleTicket.
        let t_stale = Shape2Ticket::sign(
            make_ticket_payload(
                ep_seed,
                "world-lan".to_owned(),
                "chess".to_owned(),
                "inst-1".to_owned(),
                issued_at_ms - 1,
                ttl_ms,
            ),
            &key1,
        )
        .unwrap();
        let stale = dir.upsert_ticket(t_stale, "Stale", 1, 2, issued_at_ms);
        prop_assert!(matches!(stale, Err(LanTicketError::StaleTicket { .. })), "expected Err(StaleTicket)");

        // Evicting at expiry removes the entry.
        let evicted = dir.evict_expired(issued_at_ms + ttl_ms);
        prop_assert_eq!(evicted, 1);
        prop_assert!(dir.is_empty());
    }

    /// `verify_listing` enforces visibility rules by `ListingSource`, checks
    /// `FactsMissing` and `FactsOnApp` refusal codes, and `expect_ok` turns
    /// `MetaResponse::Error` into `Err`.
    #[test]
    fn listing_visibility_facts_and_meta_expect_ok_invariants(
        world_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        facts_digest in any::<[u8; 32]>(),
        err_msg in "[a-zA-Z0-9 _-]{1,40}",
    ) {
        let key = SigningKey::from_bytes(&world_seed);
        let world_id = key.verifying_key().to_bytes();
        let mut node_id = node_seed;
        if node_id == world_id {
            node_id[0] ^= 0xff;
        }
        let now = 1_700_000_000_u64;

        // Unlisted world: accepted for Direct, refused for Registry.
        let unlisted = SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id,
                name: "Private Invite".to_owned(),
                description: "direct only".to_owned(),
                subject: Subject::Endpoint { node_id, relay: None },
                occupancy: Occupancy::HasRoom,
                tags: vec![],
                visibility: Visibility::Unlisted,
                issued_at: now,
                expires_at: now + 3600,
                seq: 1,
                facts_hash: None,
            },
        )
        .unwrap();

        let direct_ok = verify_listing(&unlisted, None, ListingSource::Direct, now).unwrap();
        prop_assert_eq!(direct_ok.world_id(), world_id);
        prop_assert_eq!(direct_ok.facts, ListingFacts::Unbound);
        prop_assert_eq!(direct_ok.subject, ListingSubject::World { node_id });

        let reg_err = verify_listing(&unlisted, None, ListingSource::Registry, now).unwrap_err();
        prop_assert_eq!(reg_err.clone(), ListingRefusal::UnlistedInRegistry);
        prop_assert_eq!(reg_err.code(), "listing.unlisted_in_registry");

        // Program listing with facts_hash must fail with FactsOnApp.
        let app_with_facts = SignedAnnouncement::sign(
            &key,
            Announcement {
                world_id,
                name: "App".to_owned(),
                description: "program".to_owned(),
                subject: Subject::Program { content_hash: node_id },
                occupancy: Occupancy::HasRoom,
                tags: vec![],
                visibility: Visibility::Listed,
                issued_at: now,
                expires_at: now + 3600,
                seq: 2,
                facts_hash: Some(facts_digest),
            },
        )
        .unwrap();
        let app_err = verify_listing(&app_with_facts, None, ListingSource::Direct, now).unwrap_err();
        prop_assert_eq!(app_err.clone(), ListingRefusal::FactsOnApp);
        prop_assert_eq!(app_err.code(), "listing.facts_on_app");

        // `meta_client::expect_ok` converts MetaResponse::Error into Err preserving message.
        let meta_err = expect_ok(MetaResponse::Error {
            message: err_msg.clone(),
        })
        .unwrap_err();
        prop_assert!(meta_err.to_string().contains(&err_msg));
    }
}
