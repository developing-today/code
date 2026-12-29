//! Property-based tests for `id_sync::discovery_join`.
//!
//! Covers `route_for` relay-policy enforcement and disclosure invariants,
//! `facts_state` digest/signature verification and tamper/drift rejection,
//! and pairwise-distinct disclosure constant guarantees.
//!
//! Refs #15646, #18843, #18908.

use ed25519_dalek::SigningKey;
use id_caps::declaration::ProviderIdentity;
use id_caps::world_facts::{
    FACTS_HASH_ALGORITHM, PersistencePolicy, SignedWorldFacts, WORLD_FACTS_FORMAT_VERSION,
    WorldFacts,
};
use id_sync::announcement::{Announcement, Occupancy, SignedAnnouncement, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

const NOW: u64 = 1_763_500_000;

fn make_facts(
    operator_seed: [u8; 32],
    world_name: &str,
    ruleset: &str,
    epoch: u64,
) -> SignedWorldFacts {
    let key = SigningKey::from_bytes(&operator_seed);
    SignedWorldFacts::sign(
        WorldFacts {
            format_version: WORLD_FACTS_FORMAT_VERSION,
            hash_algorithm: FACTS_HASH_ALGORITHM.to_owned(),
            world: world_name.to_owned(),
            operator: ProviderIdentity::from_verifying_key(&key.verifying_key()),
            epoch,
            ruleset: ruleset.to_owned(),
            exercised_capabilities: vec!["chat".to_owned()],
            persistence_policy: PersistencePolicy::LocalDurable,
            platform_digest: "00".repeat(32),
            issued_at: NOW - 60,
            expires_at: None,
        },
        &key,
    )
}

fn make_announcement(
    world_seed: [u8; 32],
    node_id: [u8; 32],
    visibility: Visibility,
    facts_hash: Option<[u8; 32]>,
    seq: u64,
) -> Result<SignedAnnouncement, TestCaseError> {
    let key = SigningKey::from_bytes(&world_seed);
    SignedAnnouncement::sign(
        &key,
        Announcement {
            world_id: key.verifying_key().to_bytes(),
            name: "Harbor".to_owned(),
            description: "audit world".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility,
            issued_at: NOW - 60,
            expires_at: NOW + 3_600,
            seq,
            facts_hash,
        },
    )
    .map_err(|err| TestCaseError::fail(format!("SignedAnnouncement::sign failed: {err}")))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `route_for` strictly enforces `relay_required`, refuses direct fallback
    /// when no relay hint is supplied, and matches disclosure strings and `Debug`.
    #[test]
    fn prop_route_for_relay_policy_and_disclosure_invariants(
        relay_required in any::<bool>(),
        relay_hint in prop::option::of("https://[a-z][a-z0-9-]{1,12}\\.example"),
    ) {
        let mut config = ClientDiscoveryConfig::fresh_self_host();
        config.relay_required = relay_required;

        let res = route_for(&config, relay_hint.as_deref());
        match (relay_required, relay_hint) {
            (true, None) => {
                prop_assert!(res.is_err());
            }
            (true, Some(url)) => {
                let Ok(route) = res else {
                    prop_assert!(false, "expected RelayOnly route when relay hint is present");
                    return Ok(());
                };
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay: url.clone() });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
                let dbg_str = format!("{route:?}");
                prop_assert!(dbg_str.contains("RelayOnly"));
                prop_assert!(dbg_str.contains(&url));
            }
            (false, maybe_url) => {
                let Ok(route) = res else {
                    prop_assert!(false, "expected DirectAllowed route when relay_required is false");
                    return Ok(());
                };
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: maybe_url });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
                let dbg_str = format!("{route:?}");
                prop_assert!(dbg_str.contains("DirectAllowed"));
            }
        }
    }

    /// `facts_state` returns `Absent` without a record, `Verified` only on exact
    /// digest + operator signature match, and `Mismatched` on unbound announcements,
    /// epoch/ruleset drift, or single-bit signature tampering.
    #[test]
    fn prop_facts_state_verifies_exact_binding_and_rejects_drift(
        world_seed in any::<[u8; 32]>(),
        op_seed in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        listed in any::<bool>(),
        epoch in 1_u64..=50_000_u64,
        byte_idx in 0_usize..64,
        bit_idx in 0_u8..8,
    ) {
        let visibility = if listed {
            Visibility::Listed
        } else {
            Visibility::Unlisted
        };
        let record = make_facts(op_seed, "harbor", "rules-v1", epoch);
        let digest = record.facts.digest_bytes();

        let ann_bound = make_announcement(world_seed, node_id, visibility, Some(digest), 1)?;
        let ann_unbound = make_announcement(world_seed, node_id, visibility, None, 2)?;

        // Absent
        let absent = facts_state(&ann_bound.announcement, None);
        prop_assert_eq!(absent.clone(), FactsState::Absent);
        prop_assert!(!absent.is_verified());
        prop_assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);

        // Verified
        let verified = facts_state(&ann_bound.announcement, Some(&record));
        prop_assert_eq!(verified.clone(), FactsState::Verified(record.clone()));
        prop_assert!(verified.is_verified());
        prop_assert_eq!(verified.disclosure(), FACTS_VERIFIED_DISCLOSURE);

        // Mismatched: unbound announcement supplied with a record
        let unbound_mis = facts_state(&ann_unbound.announcement, Some(&record));
        prop_assert_eq!(unbound_mis.clone(), FactsState::Mismatched(record.clone()));
        prop_assert!(!unbound_mis.is_verified());
        prop_assert_eq!(unbound_mis.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Mismatched: ruleset drift changes digest
        let drifted = make_facts(op_seed, "harbor", "rules-v2", epoch);
        let drift_mis = facts_state(&ann_bound.announcement, Some(&drifted));
        prop_assert_eq!(drift_mis.clone(), FactsState::Mismatched(drifted));
        prop_assert!(!drift_mis.is_verified());
        prop_assert_eq!(drift_mis.disclosure(), FACTS_MISMATCH_DISCLOSURE);

        // Mismatched: bit flip in operator signature
        let mut tampered = record.clone();
        tampered.signature[byte_idx] ^= 1_u8 << bit_idx;
        let sig_mis = facts_state(&ann_bound.announcement, Some(&tampered));
        prop_assert_eq!(sig_mis.clone(), FactsState::Mismatched(tampered));
        prop_assert!(!sig_mis.is_verified());
        prop_assert_eq!(sig_mis.disclosure(), FACTS_MISMATCH_DISCLOSURE);
    }

    /// All five disclosure constants are non-empty and pairwise distinct.
    #[test]
    fn prop_disclosure_constants_are_distinct_and_non_empty(
        idx_a in 0_usize..5,
        idx_b in 0_usize..5,
    ) {
        let all = [
            DIRECT_DISCLOSURE,
            RELAY_REQUIRED_DISCLOSURE,
            FACTS_VERIFIED_DISCLOSURE,
            FACTS_MISMATCH_DISCLOSURE,
            FACTS_ABSENT_DISCLOSURE,
        ];
        prop_assert!(!all[idx_a].is_empty());
        if idx_a != idx_b {
            prop_assert_ne!(all[idx_a], all[idx_b]);
        }
    }
}
