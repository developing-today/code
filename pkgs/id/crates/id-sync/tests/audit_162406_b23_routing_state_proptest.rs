//! Property-based tests for `federation::slices::b23_routing_state` (#10251).
//!
//! Covers canonical `RouteObservation` encode/decode round-trips and malformed
//! rejection (self-links, trailing bytes, bad domain, empty observer),
//! `RoutingState` static vs. dynamic mode and validation-due queries,
//! and `PartialTopology` + `changes` diff invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
    changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = String> {
    "peer-[a-h]"
}

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..=6),
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..=4),
        prop::collection::btree_set(arb_peer_id(), 0..=4),
        prop::collection::btree_set(arb_peer_id(), 0..=4),
        prop::collection::btree_set(arb_peer_id(), 0..=4),
    )
        .prop_map(|(links, down, current_observers, stale_observers, unobserved)| {
            PartialTopology {
                links,
                down,
                current_observers,
                stale_observers,
                unobserved,
            }
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_rejections(
        observer in arb_peer_id(),
        scope in "[a-z0-9:_-]{1,16}",
        observed_at in 0u64..=10_000,
        ttl in 0u64..=10_000,
        raw_links in prop::collection::btree_map(arb_peer_id(), arb_status(), 0..=6),
        now in 0u64..=25_000,
    ) {
        let expires_at = observed_at.saturating_add(ttl);
        let mut links = raw_links;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: links.clone(),
        };

        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(
            obs.reachable_count() + obs.unreachable_count(),
            obs.links.len()
        );

        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).expect("canonical observation must decode");
        prop_assert_eq!(&decoded, &obs);

        // Trailing bytes rejected.
        let mut trailing = encoded.clone();
        trailing.push(0x01);
        prop_assert_eq!(RouteObservation::decode(&trailing), None);

        // Corrupted domain rejected.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // Self-link must be rejected by decode.
        let mut self_links = links;
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope: scope.clone(),
            observed_at,
            expires_at,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);

        // Empty observer must be rejected by decode.
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope,
            observed_at,
            expires_at,
            links: BTreeMap::new(),
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);
    }

    #[test]
    fn topology_changes_partition_gone_peers_and_satisfy_reflexivity(
        before in arb_topology(),
        after in arb_topology(),
    ) {
        // Reflexivity: comparing a topology with itself yields empty changes.
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        // appeared == up_after \ up_before
        let expected_appeared: BTreeSet<String> = up_after.difference(&up_before).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        // vanished and lost_sight are disjoint and their union is up_before \ up_after.
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let gone_union: BTreeSet<String> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        let expected_gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        prop_assert_eq!(&gone_union, &expected_gone);

        // links_added and links_lost are disjoint.
        prop_assert!(diff.links_added.is_disjoint(&diff.links_lost));

        // has_gaps reflects non-empty stale_observers or unobserved.
        prop_assert_eq!(
            before.has_gaps(),
            !before.stale_observers.is_empty() || !before.unobserved.is_empty()
        );
    }

    #[test]
    fn routing_state_static_vs_dynamic_mode_and_validation_due(
        configured in prop::collection::btree_set(arb_peer_id(), 0..=6),
        static_links in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..=4),
        now in 0u64..=10_000,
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
        let mut state = RoutingState::new("scope:main".to_owned(), gate, policy);
        prop_assert_eq!(state.scope(), "scope:main");
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.held_observation_count(), 0);
        prop_assert_eq!(state.prune(now), 0);

        // With no observations in Dynamic mode, all configured peers are unobserved and due.
        let dyn_topo = state.topology(now);
        prop_assert_eq!(&dyn_topo.unobserved, &configured);
        prop_assert_eq!(state.validation_due(now), configured);

        // In Static mode, topology uses static_links and validation_due is empty.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert_eq!(&static_topo.links, &static_links);
        prop_assert!(state.validation_due(now).is_empty());
    }
}
