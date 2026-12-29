//! Cross-module property-based tests for `discovery_client`, `discovery_join`,
//! and `meta_client` (run 20261223-162025).
//!
//! Verifies ClientDiscoveryConfig subscription idempotence and privacy defaults,
//! visibility/publishability invariants, route_for relay-required enforcement
//! and disclosure strings, facts_state verification vs mismatch vs absence, and
//! meta_client error-unwrapping and cap constants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{
    ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE, direct_connections_allowed,
    pkarr_publishable, registry_listable,
};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use id_sync::meta_client::{MAX_RESPONSE_BYTES, META_RESPONSE_TIMEOUT, expect_ok};
use id_sync::protocol::MetaResponse;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_discovery_client_subscriptions_and_route_for_invariants(
        keys in prop::collection::vec(any::<[u8; 32]>(), 0..16),
        curated in any::<[u8; 32]>(),
        relay_required in any::<bool>(),
        relay_url in prop::option::of("https://relay-[a-z0-9]{1,8}\\.example\\.org"),
    ) {
        let mut self_host = ClientDiscoveryConfig::fresh_self_host();
        prop_assert!(self_host.subscribed_registries.is_empty());

        let hosted = ClientDiscoveryConfig::hosted_with_curated(curated);
        prop_assert!(hosted.is_subscribed(&curated));
        prop_assert_eq!(hosted.subscribed_registries.len(), 1);

        // Subscribe is idempotent (no duplicate keys) and unsubscribe removes cleanly.
        for k in &keys {
            self_host.subscribe(*k);
            self_host.subscribe(*k);
            prop_assert!(self_host.is_subscribed(k));
        }
        let mut unique = keys.clone();
        unique.sort();
        unique.dedup();
        prop_assert_eq!(self_host.subscribed_registries.len(), unique.len());

        for k in &unique {
            self_host.unsubscribe(k);
            prop_assert!(!self_host.is_subscribed(k));
        }
        prop_assert!(self_host.subscribed_registries.is_empty());

        // Visibility publication rules.
        prop_assert!(!pkarr_publishable(None));
        prop_assert!(!registry_listable(None));
        prop_assert!(pkarr_publishable(Some(Visibility::Listed)));
        prop_assert!(registry_listable(Some(Visibility::Listed)));
        prop_assert!(pkarr_publishable(Some(Visibility::Unlisted)));
        prop_assert!(!registry_listable(Some(Visibility::Unlisted)));
        prop_assert_eq!(direct_connections_allowed(relay_required), !relay_required);

        // route_for enforces relay-required mode fail-closed when no relay is provided.
        self_host.relay_required = relay_required;
        let res = route_for(&self_host, relay_url.as_deref());
        match (relay_required, relay_url) {
            (true, Some(r)) => {
                let route = res.expect("relay_required with relay must succeed");
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: r });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(res.is_err());
            }
            (false, opt) => {
                let route = res.expect("direct allowed must always succeed");
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: opt });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    #[test]
    fn prop_discovery_join_facts_state_verified_mismatch_absent(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_seed in any::<[u8; 32]>(),
        epoch in 1_u64..500,
    ) {
        let world_vk = SigningKey::from_bytes(&world_seed).verifying_key().to_bytes();
        let node_vk = SigningKey::from_bytes(&node_seed).verifying_key().to_bytes();
        let op_sk = SigningKey::from_bytes(&op_seed);

        let record = SignedWorldFacts::sign(
            WorldFacts {
                format_version: WORLD_FACTS_FORMAT_VERSION,
                hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
                world: "harbor".to_owned(),
                operator: ProviderIdentity::from_verifying_key(&op_sk.verifying_key()),
                epoch,
                ruleset: "harbor-rules".to_owned(),
                exercised_capabilities: vec!["chat.say".to_owned()],
                persistence_policy: PersistencePolicy::LocalDurable,
                platform_digest: "00".repeat(32),
                issued_at: 1_763_500_000,
                expires_at: None,
            },
            &op_sk,
        );
        let digest = record.facts.digest_bytes();

        let mut announcement = Announcement {
            world_id: world_vk,
            name: "harbor".to_owned(),
            description: "test".to_owned(),
            subject: Subject::Endpoint {
                node_id: node_vk,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 1_763_500_000,
            expires_at: 1_763_503_600,
            seq: 1,
            facts_hash: Some(digest),
        };

        // Verified case
        let verified = facts_state(&announcement, Some(&record));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);
        prop_assert!(matches!(verified, FactsState::Verified(_)));

        // Absent case
        let absent = facts_state(&announcement, None);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert!(matches!(absent, FactsState::Absent));

        // Mismatched hash case
        let mut wrong_hash = digest;
        wrong_hash[0] ^= 0xFF;
        announcement.facts_hash = Some(wrong_hash);
        let mismatch = facts_state(&announcement, Some(&record));
        prop_assert!(!mismatch.is_verified());
        prop_assert_eq!(mismatch.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(mismatch, FactsState::Mismatched(_)));

        // Unbound announcement with supplied facts -> Mismatched
        announcement.facts_hash = None;
        let unbound_mismatch = facts_state(&announcement, Some(&record));
        prop_assert!(!unbound_mismatch.is_verified());
        prop_assert!(matches!(unbound_mismatch, FactsState::Mismatched(_)));
    }

    #[test]
    fn prop_meta_client_expect_ok_and_cap_constants(
        msg in "[a-zA-Z0-9 _:-]{1,64}",
    ) {
        prop_assert_eq!(MAX_RESPONSE_BYTES, 64 * 1024 * 1024);
        prop_assert_eq!(META_RESPONSE_TIMEOUT, Duration::from_secs(45));

        let err = expect_ok(MetaResponse::Error {
            message: msg.clone(),
        })
        .unwrap_err();
        prop_assert!(err.to_string().contains(&msg));
    }
}
