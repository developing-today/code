//! Property-based tests for `id_sync::discovery_join` (Run 109).
//!
//! Covers `route_for` relay-required policy matrix and UI disclosures,
//! `facts_state` verified/mismatched/absent transitions against bound
//! `facts_hash`, and rejection of tampered operator signatures.
//!
//! Refs #4406, #15646, #18843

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

fn make_announcement(facts_hash: Option<[u8; 32]>) -> Announcement {
    Announcement {
        world_id: [1_u8; 32],
        name: "harbor".to_owned(),
        description: "join proptest".to_owned(),
        subject: Subject::Endpoint {
            node_id: [2_u8; 32],
            relay: Some("https://relay.example".to_owned()),
        },
        occupancy: Occupancy::HasRoom,
        tags: vec!["sync".to_owned()],
        visibility: Visibility::Listed,
        issued_at: 1_763_800_000,
        expires_at: 1_763_803_600,
        seq: 1,
        facts_hash,
    }
}

fn make_signed_facts(seed: u8, world: String, epoch: u64) -> SignedWorldFacts {
    let operator = SigningKey::from_bytes(&[seed; 32]);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world,
            operator: ProviderIdentity::from_verifying_key(&operator.verifying_key()),
            epoch,
            ruleset: "default-rules".to_owned(),
            exercised_capabilities: vec!["chat.say".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: 1_763_800_000,
            expires_at: None,
        },
        &operator,
    )
}

proptest! {
    /// `route_for` enforces `relay_required` across all relay presence states
    /// and returns the exact `opens_direct` flag and UI disclosure constant.
    #[test]
    fn prop_route_for_relay_required_matrix(
        relay_required in any::<bool>(),
        relay in proptest::option::of("https://[a-z0-9-]{1,16}\\.example"),
    ) {
        let config = ClientDiscoveryConfig::fresh_self_host().with_relay_required(relay_required);
        let result = route_for(&config, relay.as_deref());

        if !relay_required {
            let Ok(route) = result else {
                return Err(TestCaseError::fail("route_for failed when relay_required is false"));
            };
            prop_assert!(route.opens_direct());
            // By reference: `route` is used below (disclosure) and
            // prop_assert_eq! would move it (E0382).
            prop_assert_eq!(&route, &JoinRoute::DirectAllowed { relay });
            prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        } else if let Some(relay_url) = relay {
            let Ok(route) = result else {
                return Err(TestCaseError::fail("route_for failed when relay_required has relay"));
            };
            prop_assert!(!route.opens_direct());
            prop_assert_eq!(&route, &JoinRoute::RelayOnly { relay: relay_url });
            prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        } else {
            prop_assert!(result.is_err());
        }
    }

    /// `facts_state` returns `Absent` when no record is supplied, `Verified`
    /// iff the signature verifies and `facts_hash` matches, and `Mismatched`
    /// when `facts_hash` is missing or flipped.
    #[test]
    fn prop_facts_state_verified_mismatched_and_absent(
        seed in 1_u8..=250,
        world in "[a-z][a-z0-9-]{1,16}",
        epoch in 1_u64..=10_000,
        flip_idx in 0_usize..32,
        flip_mask in 1_u8..=255,
    ) {
        let record = make_signed_facts(seed, world, epoch);
        let digest = record.facts.digest_bytes();

        let ann_bound = make_announcement(Some(digest));
        let absent = facts_state(&ann_bound, None);
        prop_assert_eq!(&absent, &FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        let verified = facts_state(&ann_bound, Some(&record));
        prop_assert_eq!(&verified, &FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        let mut bad_digest = digest;
        bad_digest[flip_idx] ^= flip_mask;
        let ann_wrong = make_announcement(Some(bad_digest));
        let mismatched_hash = facts_state(&ann_wrong, Some(&record));
        prop_assert_eq!(&mismatched_hash, &FactsState::Mismatched(record.clone()));
        prop_assert!(!mismatched_hash.is_verified());
        prop_assert_eq!(mismatched_hash.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        let ann_unbound = make_announcement(None);
        let mismatched_unbound = facts_state(&ann_unbound, Some(&record));
        prop_assert_eq!(&mismatched_unbound, &FactsState::Mismatched(record));
        prop_assert!(!mismatched_unbound.is_verified());
    }

    /// Any single-bit mutation to a `SignedWorldFacts` signature forces
    /// `facts_state` into `FactsState::Mismatched` even with a matching hash.
    #[test]
    fn prop_facts_state_rejects_tampered_signature(
        seed in 1_u8..=250,
        flip_idx in 0_usize..64,
        flip_mask in 1_u8..=255,
    ) {
        let mut record = make_signed_facts(seed, "harbor".to_owned(), 1);
        let ann = make_announcement(Some(record.facts.digest_bytes()));
        record.signature[flip_idx] ^= flip_mask;

        let outcome = facts_state(&ann, Some(&record));
        prop_assert_eq!(&outcome, &FactsState::Mismatched(record));
        prop_assert!(!outcome.is_verified());
        prop_assert_eq!(outcome.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }
}
