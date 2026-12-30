//! Property-based tests for `id_sync::federation::slices::b23_routing_state`.
//!
//! Covers `RouteObservation` canonical wire codec round-trips and rejection
//! paths, `PartialTopology` and `changes()` invariants, and `RoutingState`
//! static/dynamic mode behavior.

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    Link, LinkStatus, OBSERVATION_DOMAIN, PartialTopology, PeerId, RouteObservation, RoutingMode,
    RoutingPolicy, RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn peer_id(idx: u8) -> PeerId {
    format!("peer-{idx:02}")
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_peer_set() -> impl Strategy<Value = BTreeSet<PeerId>> {
    prop::collection::btree_set(0u8..12u8, 0..=6)
        .prop_map(|ids| ids.into_iter().map(peer_id).collect())
}

fn arb_link_set() -> impl Strategy<Value = BTreeSet<Link>> {
    prop::collection::btree_set((0u8..10u8, 0u8..10u8), 0..=8).prop_map(|pairs| {
        pairs
            .into_iter()
            .filter(|(a, b)| a != b)
            .map(|(a, b)| (peer_id(a), peer_id(b)))
            .collect()
    })
}

fn arb_partial_topology() -> impl Strategy<Value = PartialTopology> {
    (
        arb_link_set(),
        arb_link_set(),
        arb_peer_set(),
        arb_peer_set(),
        arb_peer_set(),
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
    fn route_observation_encode_decode_roundtrip_and_metrics(
        observer_idx in 0u8..16u8,
        scope in "[a-z0-9_-]{0,16}",
        observed_at in 0u64..=10_000_000u64,
        expires_at in 0u64..=10_000_000u64,
        now in 0u64..=10_000_000u64,
        raw_links in prop::collection::btree_map(0u8..16u8, arb_link_status(), 0..=8),
    ) {
        let observer = peer_id(observer_idx);
        let links: BTreeMap<PeerId, LinkStatus> = raw_links
            .into_iter()
            .filter(|(idx, _)| *idx != observer_idx)
            .map(|(idx, status)| (peer_id(idx), status))
            .collect();

        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links,
        };

        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());
    }

    #[test]
    fn route_observation_decode_rejects_corruption_empty_observer_and_self_link(
        observer_idx in 0u8..12u8,
        scope in "[a-z0-9]{1,10}",
        observed_at in 0u64..=1_000_000u64,
        ttl in 1u64..=10_000u64,
        raw_links in prop::collection::btree_map(0u8..12u8, arb_link_status(), 0..=5),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        domain_flip_idx in 0usize..OBSERVATION_DOMAIN.len(),
        trunc_divisor in 1usize..=8usize,
    ) {
        let observer = peer_id(observer_idx);
        let links: BTreeMap<PeerId, LinkStatus> = raw_links
            .into_iter()
            .filter(|(idx, _)| *idx != observer_idx)
            .map(|(idx, status)| (peer_id(idx), status))
            .collect();

        let valid = RouteObservation {
            observer: observer.clone(),
            scope: scope.clone(),
            observed_at,
            expires_at: observed_at + ttl,
            links: links.clone(),
        };
        let encoded = valid.encode();

        // 1. Trailing bytes are rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // 2. Truncated payloads are rejected.
        let trunc_len = encoded.len().saturating_sub(trunc_divisor.min(encoded.len()));
        if trunc_len < encoded.len() {
            prop_assert_eq!(RouteObservation::decode(&encoded[..trunc_len]), None);
        }

        // 3. Corrupted domain prefix is rejected.
        let mut bad_domain = encoded;
        bad_domain[domain_flip_idx] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&bad_domain), None);

        // 4. Empty observer is rejected on decode.
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: scope.clone(),
            observed_at,
            expires_at: observed_at + ttl,
            links: links.clone(),
        };
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

        // 5. Self-link (peer == observer) is rejected on decode.
        let mut self_links = links;
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at: observed_at + ttl,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn partial_topology_and_changes_preserve_partition_invariants(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        // Reflexivity: comparing a topology to itself yields an empty diff.
        prop_assert!(changes(&before, &before).is_empty());
        prop_assert!(changes(&after, &after).is_empty());

        // has_gaps() matches stale_observers or unobserved presence.
        prop_assert_eq!(
            before.has_gaps(),
            !before.stale_observers.is_empty() || !before.unobserved.is_empty()
        );
        for observer in &before.current_observers {
            prop_assert!(before.reachable().contains(observer));
        }

        let delta = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();

        // Appeared, vanished, and lost_sight are pairwise disjoint.
        prop_assert!(delta.appeared.is_disjoint(&delta.vanished));
        prop_assert!(delta.appeared.is_disjoint(&delta.lost_sight));
        prop_assert!(delta.vanished.is_disjoint(&delta.lost_sight));

        // vanished U lost_sight == up_before \ up_after.
        let gone_union: BTreeSet<PeerId> = delta
            .vanished
            .union(&delta.lost_sight)
            .cloned()
            .collect();
        let expected_gone: BTreeSet<PeerId> = up_before.difference(&up_after).cloned().collect();
        prop_assert_eq!(gone_union, expected_gone);

        // links_added and links_lost are disjoint.
        prop_assert!(delta.links_added.is_disjoint(&delta.links_lost));
    }

    #[test]
    fn routing_state_dynamic_and_static_modes_respect_configured_peers(
        scope in "[a-z0-9_-]{1,12}",
        configured_peers in arb_peer_set(),
        static_links in arb_link_set(),
        max_ttl in 1u64..=10_000u64,
        revalidate_after in 1u64..=5_000u64,
        now in 0u64..=10_000_000u64,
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
            max_ttl,
            revalidate_after,
            configured_peers: configured_peers.clone(),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);

        prop_assert_eq!(state.scope(), scope.as_str());
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.held_observation_count(), 0);
        prop_assert_eq!(state.stale_observation_count(now), 0);
        prop_assert_eq!(state.prune(now), 0);

        let dyn_topo = state.topology(now);
        prop_assert!(dyn_topo.links.is_empty());
        prop_assert!(dyn_topo.down.is_empty());
        prop_assert!(dyn_topo.current_observers.is_empty());
        prop_assert!(dyn_topo.stale_observers.is_empty());
        prop_assert_eq!(dyn_topo.unobserved, configured_peers.clone());
        prop_assert_eq!(state.validation_due(now), configured_peers.clone());

        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        prop_assert!(state.validation_due(now).is_empty());

        let static_topo = state.topology(now);
        prop_assert_eq!(static_topo.links, static_links.clone());
        let mentioned: BTreeSet<PeerId> = static_links
            .iter()
            .flat_map(|(a, b)| [a.clone(), b.clone()])
            .collect();
        let expected_unobserved: BTreeSet<PeerId> = configured_peers
            .difference(&mentioned)
            .cloned()
            .collect();
        prop_assert_eq!(static_topo.unobserved, expected_unobserved);
    }
}
