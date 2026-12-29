#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit suite for `id_sync::federation::slices::b23_routing_state` (#10251).

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
    changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn peer_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn link_strategy() -> impl Strategy<Value = (String, String)> {
    (peer_strategy(), peer_strategy()).prop_filter("distinct peers", |(a, b)| a != b)
}

fn partial_topology_strategy() -> impl Strategy<Value = PartialTopology> {
    (
        proptest::collection::btree_set(link_strategy(), 0..6),
        proptest::collection::btree_set(link_strategy(), 0..6),
        proptest::collection::btree_set(peer_strategy(), 0..5),
        proptest::collection::btree_set(peer_strategy(), 0..5),
        proptest::collection::btree_set(peer_strategy(), 0..5),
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
    #[test]
    fn route_observation_encode_decode_roundtrip_and_strict_framing(
        observer in peer_strategy(),
        scope in peer_strategy(),
        observed_at in 0u64..10_000,
        ttl in 1u64..1_000,
        raw_links in proptest::collection::btree_map(peer_strategy(), status_strategy(), 0..6),
        trailing in any::<u8>(),
    ) {
        let mut links = raw_links;
        links.remove(&observer);

        let expected_reachable = links
            .values()
            .filter(|s| **s == LinkStatus::Reachable)
            .count();
        let expected_unreachable = links
            .values()
            .filter(|s| **s == LinkStatus::Unreachable)
            .count();

        let obs = RouteObservation {
            observer: observer.clone(),
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links,
        };
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert!(!obs.is_expired(observed_at + ttl - 1));
        prop_assert!(obs.is_expired(observed_at + ttl));
        prop_assert_eq!(obs.reachable_count(), expected_reachable);
        prop_assert_eq!(obs.unreachable_count(), expected_unreachable);

        let encoded = obs.encode();
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        let mut with_trailing = encoded.clone();
        with_trailing.push(trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        let truncated = &encoded[..encoded.len() - 1];
        prop_assert_eq!(RouteObservation::decode(truncated), None);

        let mut self_linked = obs;
        self_linked.links.insert(observer, LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_linked.encode()), None);
    }

    #[test]
    fn topology_changes_self_diff_empty_and_partition_invariants(
        before in partial_topology_strategy(),
        after in partial_topology_strategy(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        let expected_appeared: BTreeSet<_> = up_after.difference(&up_before).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let gone_union: BTreeSet<_> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        let expected_gone: BTreeSet<_> = up_before.difference(&up_after).cloned().collect();
        prop_assert_eq!(gone_union, expected_gone);

        prop_assert!(diff.links_added.is_disjoint(&diff.links_lost));
        let expected_added: BTreeSet<_> = after.links.difference(&before.links).cloned().collect();
        let expected_lost: BTreeSet<_> = before.links.difference(&after.links).cloned().collect();
        prop_assert_eq!(diff.links_added, expected_added);
        prop_assert_eq!(diff.links_lost, expected_lost);
    }

    #[test]
    fn routing_state_static_vs_dynamic_topology_and_validation_due(
        configured in proptest::collection::btree_set(peer_strategy(), 0..6),
        static_links in proptest::collection::btree_set(link_strategy(), 0..4),
        now in 0u64..10_000,
    ) {
        let gate = IngestGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 5,
            },
        );
        let policy = RoutingPolicy {
            mode: RoutingMode::Dynamic,
            max_ttl: 120,
            revalidate_after: 30,
            configured_peers: configured.clone(),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new("scope/mesh".to_owned(), gate, policy);

        let dyn_topo = state.topology(now);
        prop_assert!(dyn_topo.links.is_empty());
        prop_assert_eq!(&dyn_topo.unobserved, &configured);
        prop_assert_eq!(dyn_topo.has_gaps(), !dyn_topo.unobserved.is_empty());
        prop_assert_eq!(state.validation_due(now), dyn_topo.unobserved);
        prop_assert_eq!(state.prune(now), 0);

        state.set_mode(RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert_eq!(static_topo.links, static_links);
        prop_assert!(state.validation_due(now).is_empty());
    }
}
