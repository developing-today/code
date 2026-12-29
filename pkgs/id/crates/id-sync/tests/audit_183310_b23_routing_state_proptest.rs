//! Property-based tests for `id_sync::federation::slices::b23_routing_state` (Refs #10251).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy, RoutingState,
    changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn link_status_strategy() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

proptest! {
    #[test]
    fn route_observation_encode_decode_roundtrip_and_counts(
        observer in "[a-z]{3,10}",
        scope in "[a-z0-9-]{1,12}",
        observed_at in 0u64..=1_000_000,
        ttl in 1u64..=50_000,
        check_delta in 0u64..=100_000,
        raw_links in proptest::collection::btree_map("[a-z]{3,10}", link_status_strategy(), 0..8),
    ) {
        let mut links = raw_links;
        links.remove(&observer);
        let expires_at = observed_at.saturating_add(ttl);
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };

        let encoded = obs.encode();
        let decoded = RouteObservation::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &obs);
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        let now = observed_at.saturating_add(check_delta);
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
    }

    #[test]
    fn route_observation_decode_rejects_self_link_empty_observer_trailing_bytes_and_bad_domain(
        observer in "[a-z]{3,10}",
        scope in "[a-z]{2,8}",
        extra_byte in any::<u8>(),
        domain_flip_idx in 0usize..16,
    ) {
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at: 10,
            expires_at: 20,
            links: self_links,
        };
        prop_assert!(RouteObservation::decode(&self_obs.encode()).is_none());

        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: scope.clone(),
            observed_at: 10,
            expires_at: 20,
            links: BTreeMap::new(),
        };
        prop_assert!(RouteObservation::decode(&empty_obs.encode()).is_none());

        let valid = RouteObservation {
            observer,
            scope,
            observed_at: 10,
            expires_at: 20,
            links: BTreeMap::new(),
        };
        let mut trailing = valid.encode();
        trailing.push(extra_byte);
        prop_assert!(RouteObservation::decode(&trailing).is_none());

        let mut bad_domain = valid.encode();
        bad_domain[domain_flip_idx] ^= 0xFF;
        prop_assert!(RouteObservation::decode(&bad_domain).is_none());
    }

    #[test]
    fn changes_self_diff_is_empty_and_classifies_appeared_vanished_and_lost_sight(
        obs_a in "[a-z]{3,8}",
        peer_vanish in "[a-z]{3,8}",
        peer_lost in "[a-z]{3,8}",
        peer_new in "[a-z]{3,8}",
    ) {
        prop_assume!(obs_a != peer_vanish && obs_a != peer_lost && obs_a != peer_new);
        prop_assume!(peer_vanish != peer_lost && peer_vanish != peer_new && peer_lost != peer_new);

        let mut before = PartialTopology::default();
        before.current_observers.insert(obs_a.clone());
        before.links.insert((obs_a.clone(), peer_vanish.clone()));
        before.links.insert((obs_a.clone(), peer_lost.clone()));

        prop_assert!(changes(&before, &before).is_empty());

        let mut after = PartialTopology::default();
        after.current_observers.insert(obs_a.clone());
        after.down.insert((obs_a.clone(), peer_vanish.clone()));
        after.links.insert((obs_a.clone(), peer_new.clone()));

        let diff = changes(&before, &after);
        prop_assert!(!diff.is_empty());
        prop_assert!(diff.appeared.contains(&peer_new));
        prop_assert!(diff.vanished.contains(&peer_vanish));
        prop_assert!(!diff.lost_sight.contains(&peer_vanish));
        prop_assert!(diff.lost_sight.contains(&peer_lost));
        prop_assert!(!diff.vanished.contains(&peer_lost));
        prop_assert!(diff.links_added.contains(&(obs_a.clone(), peer_new)));
        prop_assert!(diff.links_lost.contains(&(obs_a.clone(), peer_vanish)));
        prop_assert!(diff.links_lost.contains(&(obs_a, peer_lost)));
    }

    #[test]
    fn static_mode_uses_static_links_and_disables_validation_due(
        peers in proptest::collection::btree_set("[a-z]{3,8}", 1..6),
        now in 0u64..=100_000,
    ) {
        let mut static_links = BTreeSet::new();
        let peer_vec: Vec<String> = peers.iter().cloned().collect();
        if peer_vec.len() >= 2 {
            static_links.insert((peer_vec[0].clone(), peer_vec[1].clone()));
        }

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
            configured_peers: peers.clone(),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new("scope-1".to_owned(), gate, policy);

        prop_assert_eq!(state.validation_due(now), peers.clone());
        let dyn_topo = state.topology(now);
        prop_assert_eq!(dyn_topo.unobserved.clone(), peers);
        prop_assert!(dyn_topo.has_gaps());

        state.set_mode(RoutingMode::Static);
        prop_assert!(state.validation_due(now).is_empty());
        let static_topo = state.topology(now);
        prop_assert_eq!(static_topo.links, static_links);
    }
}
