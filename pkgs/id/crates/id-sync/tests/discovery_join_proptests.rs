//! Property-based tests for `id_sync::discovery_join`.
//!
//! Covers `route_for` relay-required vs direct-allowed invariants and disclosures,
//! and `facts_state` verification/mismatch/absent transitions and disclosures.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_announcement(world_id: [u8; 32], facts_hash: Option<[u8; 32]>) -> Announcement {
    Announcement {
        world_id,
        name: "Harbor".to_owned(),
        description: "a quiet world".to_owned(),
        subject: Subject::Endpoint {
            node_id: [8; 32],
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: Vec::new(),
        visibility: Visibility::Listed,
        issued_at: NOW - 60,
        expires_at: NOW + 3_600,
        seq: 1,
        facts_hash,
    }
}

fn make_signed_facts(seed: u8, world: &str, epoch: u64) -> SignedWorldFacts {
    let sk = key(seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&sk.verifying_key()),
            epoch,
            ruleset: "harbor-rules".to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &sk,
    )
}

proptest! {
    #[test]
    fn prop_route_for_enforces_relay_required_and_disclosures(
        relay_required in any::<bool>(),
        relay in prop::option::of("https://[a-z0-9]{3,12}\\.example"),
    ) {
        let mut cfg = ClientDiscoveryConfig::fresh_self_host();
        cfg.relay_required = relay_required;

        let res = route_for(&cfg, relay.as_deref());
        match (relay_required, relay) {
            (true, None) => {
                prop_assert!(res.is_err());
            }
            (true, Some(url)) => {
                let route = res.unwrap();
                prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: url });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (false, maybe_url) => {
                let route = res.unwrap();
                prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay: maybe_url });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
        }
    }

    #[test]
    fn prop_facts_state_verified_mismatched_and_absent_invariants(
        world_seed in 1u8..=120,
        op_seed in 121u8..=240,
        epoch in 1u64..1_000,
        world_name in "[a-z]{3,12}",
        flip in 1u8..=255,
    ) {
        let world_id = key(world_seed).verifying_key().to_bytes();
        let signed = make_signed_facts(op_seed, &world_name, epoch);
        let digest = signed.facts.digest_bytes();

        // 1. Matching facts_hash + valid signature -> Verified.
        let ann_bound = make_announcement(world_id, Some(digest));
        let st_ok = facts_state(&ann_bound, Some(&signed));
        prop_assert!(st_ok.is_verified());
        prop_assert_eq!(st_ok.disclosure(), FACTS_VERIFIED_DISCLOSURE);
        prop_assert!(matches!(st_ok, FactsState::Verified(_)));

        // 2. Absent record -> Absent regardless of whether announcement binds a hash.
        let st_absent = facts_state(&ann_bound, None);
        prop_assert!(!st_absent.is_verified());
        prop_assert_eq!(st_absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
        prop_assert!(matches!(st_absent, FactsState::Absent));

        // 3. Announcement binding no hash + supplied record -> Mismatched.
        let ann_unbound = make_announcement(world_id, None);
        let st_unbound = facts_state(&ann_unbound, Some(&signed));
        prop_assert!(!st_unbound.is_verified());
        prop_assert_eq!(st_unbound.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(st_unbound, FactsState::Mismatched(_)));

        // 4. Announcement binding a flipped digest -> Mismatched.
        let mut wrong_digest = digest;
        wrong_digest[0] ^= flip;
        let ann_wrong = make_announcement(world_id, Some(wrong_digest));
        let st_wrong = facts_state(&ann_wrong, Some(&signed));
        prop_assert!(!st_wrong.is_verified());
        prop_assert_eq!(st_wrong.disclosure(), FACTS_MISMATCH_DISCLOSURE);
        prop_assert!(matches!(st_wrong, FactsState::Mismatched(_)));
    }
}
