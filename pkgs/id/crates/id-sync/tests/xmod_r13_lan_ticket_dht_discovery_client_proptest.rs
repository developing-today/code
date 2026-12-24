//! Cross-module property-based invariants across `lan_ticket`, `dht`, and
//! `discovery_client` (Run 13).
//!
//! Verifies:
//! 1. `Shape2Ticket::sign` -> `to_uri` -> `from_uri` roundtrip, expiry and
//!    TTL fail-closed checks, and `LanGameDirectory` signer-protection,
//!    stale-ticket rejection, and expiry eviction.
//! 2. `DhtPolicy` default-off, server-wide, and deduplicated sorted per-world
//!    opt-in invariants.
//! 3. `ClientDiscoveryConfig` subscription idempotence and visibility/relay
//!    predicates (`pkarr_publishable`, `registry_listable`,
//!    `direct_connections_allowed`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use ed25519_dalek::SigningKey;
use id_core::connectivity::ConnectionPathKind;
use id_sync::announcement::Visibility;
use id_sync::dht::DhtPolicy;
use id_sync::discovery_client::{
    ClientDiscoveryConfig, direct_connections_allowed, pkarr_publishable, registry_listable,
};
use id_sync::lan_ticket::{
    LanGameDirectory, LanTicketError, Shape2Ticket, Shape2TicketPayload, endpoint_ticket_for_addr,
};
use proptest::prelude::*;

fn make_payload(
    ep_seed: [u8; 32],
    world_id: String,
    app_id: String,
    instance_id: String,
    facts_hash: [u8; 32],
    issued_at_ms: u64,
    ttl_ms: u64,
    port: u16,
) -> Shape2TicketPayload {
    let endpoint_id = iroh::SecretKey::from_bytes(&ep_seed).public();
    let endpoint_ticket = endpoint_ticket_for_addr(iroh::EndpointAddr::new(endpoint_id));
    Shape2TicketPayload {
        endpoint_ticket,
        world_id,
        app_id,
        instance_id,
        hosting_shape: "solo_lan".to_owned(),
        home_relay_urls: vec!["https://relay.example.com".to_owned()],
        lan_addrs: vec![SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 20)),
            port,
        )],
        facts_hash,
        path_status: ConnectionPathKind::LanDirect,
        issued_at_ms,
        ttl_ms,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_shape2_ticket_uri_roundtrip_and_lan_directory_invariants(
        signer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        ep_seed in any::<[u8; 32]>(),
        world_id in "[a-z][a-z0-9_-]{1,16}",
        app_id in "[a-z][a-z0-9_-]{1,16}",
        instance_id in "[a-z][a-z0-9_-]{1,16}",
        facts_hash in any::<[u8; 32]>(),
        issued_at_ms in 10_000u64..1_000_000_000,
        ttl_ms in 1_000u64..1_000_000,
        port in 1024u16..65535,
    ) {
        let key = SigningKey::from_bytes(&signer_seed);
        let payload = make_payload(
            ep_seed,
            world_id.clone(),
            app_id.clone(),
            instance_id.clone(),
            facts_hash,
            issued_at_ms,
            ttl_ms,
            port,
        );

        // Zero TTL fails closed at sign time.
        let mut zero_ttl = payload.clone();
        zero_ttl.ttl_ms = 0;
        prop_assert_eq!(Shape2Ticket::sign(zero_ttl, &key), Err(LanTicketError::InvalidTtl));

        let ticket = Shape2Ticket::sign(payload.clone(), &key).unwrap();
        let uri = ticket.to_uri().unwrap();
        let now_ms = issued_at_ms + (ttl_ms / 2);
        let expires_at_ms = issued_at_ms + ttl_ms;

        // Roundtrip succeeds before expiry and fails closed at/after expiry.
        let decoded = Shape2Ticket::from_uri(&uri, Some(now_ms)).unwrap();
        prop_assert_eq!(decoded.clone(), ticket.clone());
        prop_assert!(matches!(
            Shape2Ticket::from_uri(&uri, Some(expires_at_ms)),
            Err(LanTicketError::Expired { .. })
        ), "expected Expired");
        prop_assert_eq!(
            Shape2Ticket::from_uri("https://not-a-ticket", Some(now_ms)),
            Err(LanTicketError::InvalidUriPrefix)
        );

        // Directory upsert, signer-mismatch protection, stale rejection, and eviction.
        let mut dir = LanGameDirectory::new(8);
        dir.upsert_ticket(ticket.clone(), "Game", 1, 4, now_ms).unwrap();
        prop_assert_eq!(dir.len(), 1);
        prop_assert!(dir.get(&world_id, &instance_id).is_some());

        // Different signer cannot hijack an unexpired (world_id, instance_id) entry.
        let other_key = SigningKey::from_bytes(&other_seed);
        if other_key.verifying_key().to_bytes() != key.verifying_key().to_bytes() {
            let mut hijack = payload.clone();
            hijack.issued_at_ms = issued_at_ms + 1;
            let hijack_ticket = Shape2Ticket::sign(hijack, &other_key).unwrap();
            prop_assert!(matches!(
                dir.upsert_ticket(hijack_ticket, "Game", 1, 4, now_ms),
                Err(LanTicketError::SignerMismatch { .. })
            ), "expected SignerMismatch");
        }

        // Older issued_at_ms from the same signer is rejected as stale.
        let mut older = payload;
        older.issued_at_ms = issued_at_ms - 1;
        let older_ticket = Shape2Ticket::sign(older, &key).unwrap();
        prop_assert!(matches!(
            dir.upsert_ticket(older_ticket, "Game", 1, 4, now_ms),
            Err(LanTicketError::StaleTicket { .. })
        ), "expected StaleTicket");

        // Evicting at expiry removes the entry.
        let evicted = dir.evict_expired(expires_at_ms);
        prop_assert_eq!(evicted, 1);
        prop_assert!(dir.is_empty());
    }

    #[test]
    fn prop_dht_policy_and_discovery_client_config_invariants(
        worlds in prop::collection::vec("[a-z][a-z0-9-]{0,12}", 0..8),
        server_enabled in any::<bool>(),
        curated_key in any::<[u8; 32]>(),
        extra_key in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
    ) {
        prop_assert_eq!(DhtPolicy::default(), DhtPolicy::Off);
        prop_assert!(!DhtPolicy::default().is_on());

        let server_policy = DhtPolicy::from_server(server_enabled);
        prop_assert_eq!(server_policy.is_on(), server_enabled);
        prop_assert_eq!(server_policy.opted_in().count(), 0);

        let world_policy = DhtPolicy::from_worlds(worlds.clone());
        let unique: BTreeSet<String> = worlds.into_iter().collect();
        prop_assert_eq!(world_policy.is_on(), !unique.is_empty());
        let listed: Vec<String> = world_policy.opted_in().map(str::to_owned).collect();
        let expected: Vec<String> = unique.into_iter().collect();
        prop_assert_eq!(listed, expected);

        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(!cfg.is_subscribed(&curated_key));
        cfg.subscribe(curated_key);
        cfg.subscribe(curated_key); // idempotent
        prop_assert!(cfg.is_subscribed(&curated_key));
        cfg.unsubscribe(&curated_key);
        prop_assert!(!cfg.is_subscribed(&curated_key));

        let mut hosted = ClientDiscoveryConfig::hosted_with_curated(curated_key);
        prop_assert!(hosted.is_subscribed(&curated_key));
        hosted.subscribe(extra_key);
        prop_assert!(hosted.is_subscribed(&extra_key));

        prop_assert!(!pkarr_publishable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));

        prop_assert!(!registry_listable(None));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));

        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);
    }
}
