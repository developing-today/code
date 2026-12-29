//! Property-based audit tests for [`id_sync::discovery_join`] (run 20261229-162507).
//!
//! Covers `route_for` relay-required fail-closed semantics vs direct-allowed
//! fallback, `JoinRoute::opens_direct` and `JoinRoute::disclosure` invariants,
//! `facts_state` absent-record behavior regardless of bound `facts_hash`, and
//! disclosure string uniqueness.
//!
//! Refs #15646, #18843.

use std::collections::BTreeSet;

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state, route_for,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn route_for_enforces_relay_required_and_direct_disclosures(
        relay_required in any::<bool>(),
        facts_required in any::<bool>(),
        relay_hint in prop::option::of("https://[a-z0-9-]{1,16}\\.example\\.net"),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: Vec::new(),
            relay_required,
            facts_required,
        };

        let result = route_for(&config, relay_hint.as_deref());
        match (relay_required, relay_hint) {
            (false, hint) => {
                let route = result.map_err(|err| {
                    TestCaseError::fail(format!("direct-allowed route_for failed: {err}"))
                })?;
                prop_assert_eq!(route.clone(), JoinRoute::DirectAllowed { relay: hint });
                prop_assert!(route.opens_direct());
                prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
            }
            (true, Some(relay)) => {
                let route = result.map_err(|err| {
                    TestCaseError::fail(format!("relay-only route_for failed: {err}"))
                })?;
                prop_assert_eq!(route.clone(), JoinRoute::RelayOnly { relay });
                prop_assert!(!route.opens_direct());
                prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
            }
            (true, None) => {
                prop_assert!(result.is_err());
            }
        }
    }

    #[test]
    fn facts_state_none_is_always_absent_with_warning_disclosure(
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
        seq in any::<u64>(),
        issued_at in 0u64..=1_900_000_000u64,
        ttl in 1u64..=86_400u64,
    ) {
        let announcement = Announcement {
            world_id,
            name: "AuditWorld".to_owned(),
            description: "discovery join property test".to_owned(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at,
            expires_at: issued_at.saturating_add(ttl),
            seq,
            facts_hash,
        };

        let state = facts_state(&announcement, None);
        prop_assert_eq!(state.clone(), FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}

#[test]
fn discovery_join_disclosures_are_non_empty_and_distinct() {
    let disclosures = [
        DIRECT_DISCLOSURE,
        RELAY_REQUIRED_DISCLOSURE,
        FACTS_VERIFIED_DISCLOSURE,
        FACTS_MISMATCH_DISCLOSURE,
        FACTS_ABSENT_DISCLOSURE,
    ];
    let mut seen = BTreeSet::new();
    for text in disclosures {
        assert!(!text.is_empty());
        assert!(seen.insert(text));
    }
    assert_eq!(seen.len(), disclosures.len());
}
