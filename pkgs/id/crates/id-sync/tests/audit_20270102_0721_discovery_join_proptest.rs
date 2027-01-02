#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
//! Property-based tests for `id_sync::discovery_join`.
//!
//! Covers `route_for` relay-required vs direct-allowed invariants, `JoinRoute`
//! helper predicates and disclosures, and `FactsState` disclosure constants.

use std::collections::BTreeSet;

use id_sync::discovery_client::{ClientDiscoveryConfig, RELAY_REQUIRED_DISCLOSURE};
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, route_for,
};
use proptest::prelude::*;

#[test]
fn disclosure_constants_are_distinct_and_non_empty() {
    let disclosures: BTreeSet<&str> = [
        DIRECT_DISCLOSURE,
        RELAY_REQUIRED_DISCLOSURE,
        FACTS_VERIFIED_DISCLOSURE,
        FACTS_MISMATCH_DISCLOSURE,
        FACTS_ABSENT_DISCLOSURE,
    ]
    .into_iter()
    .collect();
    assert_eq!(disclosures.len(), 5);
    assert!(disclosures.iter().all(|text| !text.is_empty()));

    let absent = FactsState::Absent;
    assert!(!absent.is_verified());
    assert_eq!(absent.disclosure(), FACTS_ABSENT_DISCLOSURE);
}

proptest! {
    #[test]
    fn route_for_relay_required_blocks_missing_relay_and_forbids_direct(
        relay in "https://[a-z0-9-]{1,20}\\.example\\.org",
        facts_required in any::<bool>(),
        subscribed in prop::collection::vec(any::<[u8; 32]>(), 0..4),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: subscribed,
            relay_required: true,
            facts_required,
        };

        // Without a relay, relay-required mode must refuse to fall back to direct.
        prop_assert!(route_for(&config, None).is_err());

        // With a relay, route must be RelayOnly and never open direct connections.
        let route = route_for(&config, Some(relay.as_str()))
            .map_err(|err| TestCaseError::fail(format!("relay-only route failed: {err}")))?;
        prop_assert!(!route.opens_direct());
        prop_assert_eq!(route.disclosure(), RELAY_REQUIRED_DISCLOSURE);
        prop_assert_eq!(route, JoinRoute::RelayOnly { relay });
    }

    #[test]
    fn route_for_direct_allowed_preserves_optional_relay_hint(
        relay in prop::option::of("https://[a-z0-9-]{1,20}\\.example\\.org"),
        facts_required in any::<bool>(),
        subscribed in prop::collection::vec(any::<[u8; 32]>(), 0..4),
    ) {
        let config = ClientDiscoveryConfig {
            subscribed_registries: subscribed,
            relay_required: false,
            facts_required,
        };

        let route = route_for(&config, relay.as_deref())
            .map_err(|err| TestCaseError::fail(format!("direct-allowed route failed: {err}")))?;
        prop_assert!(route.opens_direct());
        prop_assert_eq!(route.disclosure(), DIRECT_DISCLOSURE);
        prop_assert_eq!(route, JoinRoute::DirectAllowed { relay });
    }
}
