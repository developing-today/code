//! Property-based tests for [`id_sync::federation::slices::b23_routing_state`].
//!
//! Covers `RouteObservation::encode`/`decode` round-trips and malformed/tampered
//! refusal (domain mismatch, trailing bytes, truncation, empty observer,
//! self-link), `PartialTopology::reachable` and `changes` symmetry, and
//! `RoutingState` static vs. dynamic mode invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
    changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_peer_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,10}"
}

fn arb_observation() -> impl Strategy<Value = RouteObservation> {
    (
        arb_peer_id(),
        "[a-z][a-z0-9/:-]{1,12}",
        any::<u64>(),
        any::<u64>(),
        prop::collection::btree_map(arb_peer_id(), arb_link_status(), 0..6),
    )
        .prop_map(|(observer, scope, observed_at, expires_at, mut links)| {
            // Self-links are refused by decode; remove observer from links map.
            links.remove(&observer);
            RouteObservation {
                observer,
                scope,
                observed_at,
                expires_at,
                links,
            }
        })
}

fn arb_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..4),
        prop::collection::btree_set(arb_peer_id(), 0..5),
        prop::collection::btree_set(arb_peer_id(), 0..4),
        prop::collection::btree_set(arb_peer_id(), 0..4),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn route_observation_encode_decode_roundtrip_and_refusals(
        obs in arb_observation(),
        extra in prop::collection::vec(any::<u8>(), 1..=12),
        trunc_pick in any::<usize>(),
    ) {
        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).expect("valid observation decodes");
        prop_assert_eq!(&decoded, &obs);

        // Appending trailing bytes must be refused.
        let mut with_extra = encoded.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert!(RouteObservation::decode(&with_extra).is_none());

        // Strict prefix truncation must be refused.
        let cut = trunc_pick % encoded.len();
        prop_assert!(RouteObservation::decode(&encoded[..cut]).is_none());

        // Corrupting the domain prefix must be refused.
        let mut bad_domain = encoded;
        bad_domain[0] ^= 0x01;
        prop_assert!(RouteObservation::decode(&bad_domain).is_none());
    }

    #[test]
    fn route_observation_decode_rejects_empty_observer_and_self_link(
        peer in arb_peer_id(),
        status in arb_link_status(),
    ) {
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: "world/main".to_owned(),
            observed_at: 10,
            expires_at: 20,
            links: BTreeMap::new(),
        };
        prop_assert!(RouteObservation::decode(&empty_obs.encode()).is_none());

        let mut self_links = BTreeMap::new();
        self_links.insert(peer.clone(), status);
        let self_obs = RouteObservation {
            observer: peer,
            scope: "world/main".to_owned(),
            observed_at: 10,
            expires_at: 20,
            links: self_links,
        };
        prop_assert!(RouteObservation::decode(&self_obs.encode()).is_none());
    }

    #[test]
    fn topology_changes_self_diff_is_empty_and_symmetric(
        a in arb_topology(),
        b in arb_topology(),
    ) {
        prop_assert!(changes(&a, &a).is_empty(), "self-diff must be empty");

        let ab = changes(&a, &b);
        let ba = changes(&b, &a);
        // Current contract (b23_routing_state::changes): a peer that disappears
        // is `vanished` only when the after-state reports it down, otherwise it
        // is `lost_sight`; symmetry therefore holds for vanished ∪ lost_sight.
        let ba_gone: std::collections::BTreeSet<_> = ba.vanished.union(&ba.lost_sight).cloned().collect();
        let ab_gone: std::collections::BTreeSet<_> = ab.vanished.union(&ab.lost_sight).cloned().collect();
        prop_assert_eq!(&ab.appeared, &ba_gone);
        prop_assert_eq!(&ab_gone, &ba.appeared);
        prop_assert_eq!(&ab.links_added, &ba.links_lost);
        prop_assert_eq!(&ab.links_lost, &ba.links_added);

        // Every endpoint in `links` must appear in `reachable()`.
        let reach = a.reachable();
        for (src, dst) in &a.links {
            prop_assert!(reach.contains(src));
            prop_assert!(reach.contains(dst));
        }
    }

    #[test]
    fn static_mode_exposes_exact_static_links_and_empty_prune(
        configured in prop::collection::btree_set(arb_peer_id(), 0..5),
        static_links in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..5),
        now in 0u64..100_000u64,
    ) {
        let policy = RoutingPolicy {
            mode: RoutingMode::Static,
            max_ttl: 600,
            revalidate_after: 300,
            configured_peers: configured.clone(),
            static_links: static_links.clone(),
        };
        let gate = IngestGate::new(Vec::new(), FreshnessWindow { max_age: 600, max_future_skew: 60 });
        let mut state = RoutingState::new("world/main".to_owned(), gate, policy);
        let topo = state.topology(now);
        prop_assert_eq!(topo.links, static_links);
        prop_assert!(topo.down.is_empty());
        prop_assert_eq!(state.prune(now), 0);
        prop_assert!(state.validation_due(now).is_empty());

        // Switching to Dynamic with no observations marks all configured peers unobserved.
        state.set_mode(RoutingMode::Dynamic);
        let dyn_topo = state.topology(now);
        prop_assert!(dyn_topo.links.is_empty());
        prop_assert_eq!(dyn_topo.unobserved, configured);
    }
}
