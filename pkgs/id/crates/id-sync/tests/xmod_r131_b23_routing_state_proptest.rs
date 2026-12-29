//! Property-based tests for `id_sync::federation::slices::b23_routing_state`
//! (Run 131 audit, Refs #10251, #4406).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use proptest::prelude::*;

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_peer() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("p0".to_owned()),
        Just("p1".to_owned()),
        Just("p2".to_owned()),
        Just("p3".to_owned()),
        Just("p4".to_owned()),
    ]
}

fn arb_topology() -> impl Strategy<Value = PartialTopology> {
    (
        proptest::collection::btree_set((arb_peer(), arb_peer()), 0..6),
        proptest::collection::btree_set((arb_peer(), arb_peer()), 0..6),
        proptest::collection::btree_set(arb_peer(), 0..5),
        proptest::collection::btree_set(arb_peer(), 0..5),
        proptest::collection::btree_set(arb_peer(), 0..5),
    )
        .prop_map(
            |(links, down, current_observers, stale_observers, unobserved)| PartialTopology {
                links,
                down,
                current_observers,
                stale_observers,
                unobserved,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_helpers(
        observer in "obs-[a-z]{1,8}",
        scope in "scope-[a-z]{1,8}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        now in any::<u64>(),
        peers in proptest::collection::btree_map("peer-[a-z]{1,8}", arb_status(), 0..8),
    ) {
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links: peers,
        };
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let mut with_trailing = encoded.clone();
        with_trailing.push(0x00);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        let truncated = &encoded[..encoded.len().saturating_sub(1)];
        prop_assert_eq!(RouteObservation::decode(truncated), None);

        let mut wrong_domain = encoded;
        if let Some(first) = wrong_domain.first_mut() {
            *first ^= 0xFF;
        }
        prop_assert_eq!(RouteObservation::decode(&wrong_domain), None);
    }

    #[test]
    fn route_observation_decode_rejects_self_link_empty_observer_and_bad_status(
        observer in "obs-[a-z]{1,8}",
        scope in "scope-[a-z]{1,8}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        bad_tag in prop_oneof![Just(0u8), 3u8..=255u8],
    ) {
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: BTreeMap::new(),
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

        let mut valid_links = BTreeMap::new();
        valid_links.insert("other-peer".to_owned(), LinkStatus::Reachable);
        let valid_obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links: valid_links,
        };
        let mut bad_bytes = valid_obs.encode();
        if let Some(last) = bad_bytes.last_mut() {
            *last = bad_tag;
        }
        prop_assert_eq!(RouteObservation::decode(&bad_bytes), None);
    }

    #[test]
    fn partial_topology_changes_symmetry_and_partition_invariants(
        before in arb_topology(),
        after in arb_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());
        prop_assert_eq!(
            before.has_gaps(),
            !before.stale_observers.is_empty() || !before.unobserved.is_empty()
        );

        let c = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();
        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        let expected_gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        let reported_down: BTreeSet<String> = after.down.iter().map(|(_, p)| p.clone()).collect();

        prop_assert_eq!(c.appeared.clone(), expected_appeared);
        prop_assert!(c.vanished.is_disjoint(&c.lost_sight));
        let union_gone: BTreeSet<String> = c.vanished.union(&c.lost_sight).cloned().collect();
        prop_assert_eq!(union_gone, expected_gone);
        for p in &c.vanished {
            prop_assert!(reported_down.contains(p));
        }
        for p in &c.lost_sight {
            prop_assert!(!reported_down.contains(p));
        }

        let expected_added: BTreeSet<(String, String)> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<(String, String)> = before.links.difference(&after.links).cloned().collect();
        prop_assert_eq!(c.links_added, expected_added);
        prop_assert_eq!(c.links_lost, expected_lost);
    }
}
