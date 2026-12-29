#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b23_routing_state`] (Run 116).
//!
//! Covers canonical `RouteObservation` encode/decode round-trips and strict malformed-wire
//! rejection (wrong domain, trailing bytes, truncation, empty observer, self-links, invalid
//! status tags), `ttl` / `is_expired` / link-count accounting, `PartialTopology::reachable`
//! and `has_gaps` invariants, `changes()` reflexivity and vanished-vs-lost-sight partitioning,
//! and `RoutingState` dynamic vs static mode semantics.
//!
//! Refs #10251, #9110.

use std::collections::BTreeSet;

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, RoutingMode, RoutingPolicy,
    RoutingState, changes,
};
use id_sync::federation::slices::b32_ingest_gate::{FreshnessWindow, IngestGate};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = String> {
    "peer-[a-z0-9]{1,8}"
}

fn arb_scope() -> impl Strategy<Value = String> {
    "scope-[a-z0-9]{1,8}"
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_valid_observation() -> impl Strategy<Value = RouteObservation> {
    (
        arb_peer_id(),
        arb_scope(),
        0u64..1_000_000,
        1u64..100_000,
        prop::collection::btree_map(arb_peer_id(), arb_link_status(), 0..8),
    )
        .prop_map(|(observer, scope, observed_at, ttl, mut links)| {
            links.remove(&observer);
            RouteObservation {
                observer,
                scope,
                observed_at,
                expires_at: observed_at.saturating_add(ttl),
                links,
            }
        })
}

fn arb_partial_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..8),
        prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..8),
        prop::collection::btree_set(arb_peer_id(), 0..6),
        prop::collection::btree_set(arb_peer_id(), 0..6),
        prop::collection::btree_set(arb_peer_id(), 0..6),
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
    fn route_observation_canonical_roundtrip_and_helpers(
        obs in arb_valid_observation(),
        now in 0u64..2_000_000,
        extra_byte in any::<u8>(),
    ) {
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&encoded), Some(obs.clone()));

        // Helper invariants.
        prop_assert_eq!(obs.ttl(), obs.expires_at.saturating_sub(obs.observed_at));
        prop_assert_eq!(obs.is_expired(now), now >= obs.expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.push(extra_byte);
        prop_assert_eq!(RouteObservation::decode(&with_trailing), None);

        // Any strict prefix truncation must be rejected.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert_eq!(RouteObservation::decode(truncated), None);

        // Wrong domain prefix must be rejected.
        let mut wrong_domain = encoded;
        wrong_domain[0] ^= 0xFF;
        prop_assert_eq!(RouteObservation::decode(&wrong_domain), None);
    }

    #[test]
    fn route_observation_decode_rejects_self_link_empty_observer_and_bad_tag(
        obs in arb_valid_observation(),
        bad_tag in prop_oneof![Just(0u8), 3u8..=u8::MAX],
    ) {
        // Empty observer is rejected even if encoded cleanly.
        let mut empty_obs = obs.clone();
        empty_obs.observer = String::new();
        prop_assert_eq!(RouteObservation::decode(&empty_obs.encode()), None);

        // Self-link (observer in links) is rejected by decode.
        let mut self_link = obs.clone();
        self_link.links.insert(self_link.observer.clone(), LinkStatus::Reachable);
        prop_assert_eq!(RouteObservation::decode(&self_link.encode()), None);

        // Invalid status tag on the last link byte is rejected.
        if !obs.links.is_empty() {
            let mut bad_bytes = obs.encode();
            let last = bad_bytes.len() - 1;
            bad_bytes[last] = bad_tag;
            prop_assert_eq!(RouteObservation::decode(&bad_bytes), None);
        }
    }

    #[test]
    fn changes_reflexivity_and_vanished_vs_lost_sight_partition(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        // Reflexivity: comparing a topology to itself yields an empty change.
        prop_assert!(changes(&before, &before).is_empty());

        // PartialTopology::reachable and has_gaps invariants.
        let up_before = before.reachable();
        let up_after = after.reachable();
        for obs in &before.current_observers {
            prop_assert!(up_before.contains(obs));
        }
        for (a, b) in &before.links {
            prop_assert!(up_before.contains(a));
            prop_assert!(up_before.contains(b));
        }
        prop_assert_eq!(
            before.has_gaps(),
            !before.stale_observers.is_empty() || !before.unobserved.is_empty()
        );

        let diff = changes(&before, &after);
        let gone: BTreeSet<String> = up_before.difference(&up_after).cloned().collect();
        let union_gone: BTreeSet<String> = diff.vanished.union(&diff.lost_sight).cloned().collect();

        // Vanished and lost_sight partition `up_before \ up_after` cleanly.
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        prop_assert!(diff.appeared.is_disjoint(&diff.vanished));
        prop_assert!(diff.appeared.is_disjoint(&diff.lost_sight));
        prop_assert_eq!(union_gone, gone);

        let reported_down: BTreeSet<&String> = after.down.iter().map(|(_, p)| p).collect();
        for p in &diff.vanished {
            prop_assert!(reported_down.contains(p));
        }
        for p in &diff.lost_sight {
            prop_assert!(!reported_down.contains(p));
        }

        prop_assert_eq!(
            diff.links_added,
            after.links.difference(&before.links).cloned().collect()
        );
        prop_assert_eq!(
            diff.links_lost,
            before.links.difference(&after.links).cloned().collect()
        );
        prop_assert_eq!(
            diff.went_stale,
            after.stale_observers.difference(&before.stale_observers).cloned().collect()
        );
    }

    #[test]
    fn routing_state_static_vs_dynamic_mode_invariants(
        scope in arb_scope(),
        configured_peers in prop::collection::btree_set(arb_peer_id(), 0..6),
        static_links in prop::collection::btree_set((arb_peer_id(), arb_peer_id()), 0..6),
        now in 0u64..100_000,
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
            configured_peers: configured_peers.clone(),
            static_links: static_links.clone(),
        };
        let mut state = RoutingState::new(scope.clone(), gate, policy);
        prop_assert_eq!(state.scope(), scope.as_str());
        prop_assert_eq!(state.mode(), RoutingMode::Dynamic);
        prop_assert_eq!(state.held_observation_count(), 0);
        prop_assert_eq!(state.stale_observation_count(now), 0);

        // With no held observations in Dynamic mode, all configured peers are unobserved and due.
        let dyn_topo = state.topology(now);
        prop_assert!(dyn_topo.links.is_empty());
        prop_assert_eq!(dyn_topo.unobserved, configured_peers.clone());
        prop_assert_eq!(state.validation_due(now), configured_peers);

        // Switching to Static mode exposes static_links and validates nothing.
        state.set_mode(RoutingMode::Static);
        prop_assert_eq!(state.mode(), RoutingMode::Static);
        let static_topo = state.topology(now);
        prop_assert_eq!(static_topo.links, static_links);
        prop_assert!(state.validation_due(now).is_empty());
    }
}
