#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use proptest::collection::{btree_map, btree_set, vec};
use proptest::prelude::*;

fn arb_peer_id() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("peer-alpha".to_string()),
        Just("peer-beta".to_string()),
        Just("peer-gamma".to_string()),
        Just("peer-delta".to_string()),
        Just("peer-epsilon".to_string()),
        Just("peer-zeta".to_string()),
    ]
}

fn arb_scope() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("scope-main".to_string()),
        Just("scope-edge".to_string()),
        Just("scope-mesh".to_string()),
        Just(String::new()),
    ]
}

fn arb_link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn arb_valid_observation() -> impl Strategy<Value = RouteObservation> {
    (
        arb_peer_id(),
        arb_scope(),
        any::<u64>(),
        any::<u64>(),
        btree_map(arb_peer_id(), arb_link_status(), 0..=6),
    )
        .prop_map(|(observer, scope, observed_at, expires_at, mut links)| {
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

fn arb_link() -> impl Strategy<Value = (String, String)> {
    (arb_peer_id(), arb_peer_id())
}

fn arb_partial_topology() -> impl Strategy<Value = PartialTopology> {
    (
        btree_set(arb_link(), 0..=8),
        btree_set(arb_link(), 0..=8),
        btree_set(arb_peer_id(), 0..=6),
        btree_set(arb_peer_id(), 0..=6),
        btree_set(arb_peer_id(), 0..=6),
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
    fn route_observation_encode_decode_roundtrip_and_link_counts(
        obs in arb_valid_observation(),
    ) {
        let encoded = obs.encode();
        prop_assert!(encoded.starts_with(OBSERVATION_DOMAIN));

        let decoded = RouteObservation::decode(&encoded);
        prop_assert_eq!(decoded, Some(obs.clone()));

        prop_assert_eq!(
            obs.reachable_count() + obs.unreachable_count(),
            obs.links.len()
        );
    }

    #[test]
    fn route_observation_decode_rejects_truncation_trailing_bytes_and_invalid_observer(
        obs in arb_valid_observation(),
        trailing in vec(any::<u8>(), 1..=8),
        cut_ratio in 0usize..1000usize,
        corrupt_idx in 0usize..OBSERVATION_DOMAIN.len(),
        status in arb_link_status(),
    ) {
        let encoded = obs.encode();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(RouteObservation::decode(&with_trailing).is_none());

        let cut_len = cut_ratio % encoded.len();
        prop_assert!(RouteObservation::decode(&encoded[..cut_len]).is_none());

        let mut bad_domain = encoded;
        bad_domain[corrupt_idx] ^= 0xFF;
        prop_assert!(RouteObservation::decode(&bad_domain).is_none());

        let mut self_link_obs = obs.clone();
        self_link_obs.links.insert(self_link_obs.observer.clone(), status);
        prop_assert!(RouteObservation::decode(&self_link_obs.encode()).is_none());

        let mut empty_obs = obs;
        empty_obs.observer.clear();
        prop_assert!(RouteObservation::decode(&empty_obs.encode()).is_none());
    }

    #[test]
    fn route_observation_expiry_and_ttl_invariants(
        obs in arb_valid_observation(),
        t1 in any::<u64>(),
        t2 in any::<u64>(),
    ) {
        prop_assert_eq!(obs.is_expired(t1), t1 >= obs.expires_at);
        prop_assert_eq!(obs.ttl(), obs.expires_at.saturating_sub(obs.observed_at));

        if obs.expires_at > obs.observed_at {
            prop_assert!(obs.ttl() > 0);
            prop_assert!(!obs.is_expired(obs.observed_at));
            prop_assert!(obs.is_expired(obs.expires_at));
        } else {
            prop_assert_eq!(obs.ttl(), 0);
        }

        let (earlier, later) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
        if obs.is_expired(earlier) {
            prop_assert!(obs.is_expired(later));
        }
    }

    #[test]
    fn partial_topology_reachable_and_has_gaps_invariants(
        topo in arb_partial_topology(),
    ) {
        prop_assert_eq!(
            topo.has_gaps(),
            !topo.stale_observers.is_empty() || !topo.unobserved.is_empty()
        );

        let reachable = topo.reachable();
        let mut expected = topo.current_observers.clone();
        for (a, b) in &topo.links {
            expected.insert(a.clone());
            expected.insert(b.clone());
        }
        prop_assert_eq!(reachable, expected);
    }

    #[test]
    fn topology_changes_is_irreflexive_and_partitions_gone_peers(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let diff = changes(&before, &after);
        let up_before = before.reachable();
        let up_after = after.reachable();
        let reported_down: BTreeSet<String> =
            after.down.iter().map(|(_, peer)| peer.clone()).collect();

        let expected_appeared: BTreeSet<String> =
            up_after.difference(&up_before).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));

        let mut gone_union = diff.vanished.clone();
        gone_union.extend(diff.lost_sight.iter().cloned());
        let expected_gone: BTreeSet<String> =
            up_before.difference(&up_after).cloned().collect();
        prop_assert_eq!(gone_union, expected_gone);

        for peer in &diff.vanished {
            prop_assert!(reported_down.contains(peer));
        }
        for peer in &diff.lost_sight {
            prop_assert!(!reported_down.contains(peer));
        }
    }

    #[test]
    fn topology_changes_links_are_antisymmetric_and_reconstruct_after(
        before in arb_partial_topology(),
        after in arb_partial_topology(),
    ) {
        let fwd = changes(&before, &after);
        let rev = changes(&after, &before);

        prop_assert_eq!(&fwd.links_added, &rev.links_lost);
        prop_assert_eq!(&fwd.links_lost, &rev.links_added);

        let mut reconstructed: BTreeSet<(String, String)> = before
            .links
            .difference(&fwd.links_lost)
            .cloned()
            .collect();
        reconstructed.extend(fwd.links_added.iter().cloned());
        prop_assert_eq!(reconstructed, after.links);

        let expected_stale: BTreeSet<String> = after
            .stale_observers
            .difference(&before.stale_observers)
            .cloned()
            .collect();
        prop_assert_eq!(fwd.went_stale, expected_stale);
    }
}
