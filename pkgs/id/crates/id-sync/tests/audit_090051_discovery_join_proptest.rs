//! Property-based tests for `id_sync::discovery_join` route disclosures,
//! direct-connection predicates, and absent pre-join facts state invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::announcement::{Announcement, Occupancy, Subject, Visibility};
use id_sync::discovery_client::RELAY_REQUIRED_DISCLOSURE;
use id_sync::discovery_join::{
    DIRECT_DISCLOSURE, FACTS_ABSENT_DISCLOSURE, FACTS_MISMATCH_DISCLOSURE,
    FACTS_VERIFIED_DISCLOSURE, FactsState, JoinRoute, facts_state,
};
use proptest::prelude::*;

proptest! {
    /// `JoinRoute::RelayOnly` never opens a direct connection and always emits
    /// `RELAY_REQUIRED_DISCLOSURE`, while `JoinRoute::DirectAllowed` always
    /// permits direct connections and emits `DIRECT_DISCLOSURE`.
    #[test]
    fn join_route_direct_flag_and_disclosure_invariants(
        relay in r"[a-z]{1,12}\.example\.org".prop_map(|h| format!("https://{h}")),
        opt_relay in prop::option::of(r"[a-z]{1,12}\.example\.org".prop_map(|h| format!("https://{h}"))),
    ) {
        let relay_only = JoinRoute::RelayOnly { relay };
        prop_assert!(!relay_only.opens_direct());
        prop_assert_eq!(relay_only.disclosure(), RELAY_REQUIRED_DISCLOSURE);

        let direct = JoinRoute::DirectAllowed { relay: opt_relay };
        prop_assert!(direct.opens_direct());
        prop_assert_eq!(direct.disclosure(), DIRECT_DISCLOSURE);
        prop_assert_ne!(relay_only.disclosure(), direct.disclosure());
    }

    /// Supplying `None` as the pre-join facts record always produces
    /// `FactsState::Absent`, regardless of whether the announcement binds a
    /// `facts_hash` or what metadata it carries.
    #[test]
    fn absent_facts_record_always_yields_absent_state(
        world_id in any::<[u8; 32]>(),
        node_id in any::<[u8; 32]>(),
        name in "[a-zA-Z0-9_-]{1,24}",
        seq in any::<u64>(),
        facts_hash in prop::option::of(any::<[u8; 32]>()),
    ) {
        let ann = Announcement {
            world_id,
            name,
            description: String::new(),
            subject: Subject::Endpoint {
                node_id,
                relay: None,
            },
            occupancy: Occupancy::HasRoom,
            tags: Vec::new(),
            visibility: Visibility::Listed,
            issued_at: 100,
            expires_at: 200,
            seq,
            facts_hash,
        };

        let state = facts_state(&ann, None);
        prop_assert_eq!(&state, &FactsState::Absent);
        prop_assert!(!state.is_verified());
        prop_assert_eq!(state.disclosure(), FACTS_ABSENT_DISCLOSURE);
    }
}

#[test]
fn disclosure_constants_are_non_empty_and_distinct() {
    let all = [
        RELAY_REQUIRED_DISCLOSURE,
        DIRECT_DISCLOSURE,
        FACTS_VERIFIED_DISCLOSURE,
        FACTS_MISMATCH_DISCLOSURE,
        FACTS_ABSENT_DISCLOSURE,
    ];
    for (i, a) in all.iter().enumerate() {
        assert!(!a.is_empty());
        for (j, b) in all.iter().enumerate() {
            if i != j {
                assert_ne!(a, b);
            }
        }
    }
}
