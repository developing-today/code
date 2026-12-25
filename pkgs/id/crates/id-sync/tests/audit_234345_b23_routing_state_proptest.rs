//! Property-based tests for `id_sync::federation::slices::b23_routing_state`.
//!
//! Covers `RouteObservation` canonical encode/decode round-trips, fail-closed rejection
//! of wrong domains, trailing bytes, truncated buffers, empty observers, and self-links,
//! `is_expired` / `ttl` / link-count invariants, and `PartialTopology` / `changes`
//! set-partition laws.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use proptest::prelude::*;

fn arb_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![
        Just(LinkStatus::Reachable),
        Just(LinkStatus::Unreachable),
    ]
}

proptest! {
    #[test]
    fn route_observation_encode_decode_roundtrip_and_counts(
        observer in "obs-[a-z0-9]{1,12}",
        scope in "[a-z0-9._-]{0,24}",
        observed_at in 0u64..100_000,
        ttl in 0u64..100_000,
        now in 0u64..250_000,
        entries in prop::collection::btree_map("peer-[a-z0-9]{1,12}", arb_status(), 0..12)
    ) {
        let expires_at = observed_at + ttl;
        let obs = RouteObservation {
            observer,
            scope,
            observed_at,
            expires_at,
            links: entries,
        };
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert_eq!(obs.is_expired(now), now >= expires_at);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), obs.links.len());

        let wire = obs.encode();
        prop_assert!(wire.starts_with(OBSERVATION_DOMAIN));
        let decoded = RouteObservation::decode(&wire).expect("canonical observation decodes");
        prop_assert_eq!(decoded, obs);
    }

    #[test]
    fn route_observation_decode_rejects_trailing_truncated_empty_and_self_link(
        observer in "obs-[a-z0-9]{1,10}",
        peer in "peer-[a-z0-9]{1,10}",
        trailing in prop::collection::vec(any::<u8>(), 1..8),
        cut in 1usize..32
    ) {
        let mut links = BTreeMap::new();
        links.insert(peer, LinkStatus::Reachable);
        let obs = RouteObservation {
            observer: observer.clone(),
            scope: "s1".to_owned(),
            observed_at: 10,
            expires_at: 20,
            links,
        };
        let wire = obs.encode();

        // Trailing bytes rejected.
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(RouteObservation::decode(&with_trailing).is_none());

        // Truncated buffer rejected.
        let trunc_len = wire.len().saturating_sub(cut).min(wire.len() - 1);
        prop_assert!(RouteObservation::decode(&wire[..trunc_len]).is_none());

        // Wrong domain prefix rejected.
        let mut bad_domain = wire;
        bad_domain[0] ^= 0xFF;
        prop_assert!(RouteObservation::decode(&bad_domain).is_none());

        // Empty observer rejected.
        let empty_obs = RouteObservation {
            observer: String::new(),
            scope: "s1".to_owned(),
            observed_at: 10,
            expires_at: 20,
            links: BTreeMap::new(),
        };
        prop_assert!(RouteObservation::decode(&empty_obs.encode()).is_none());

        // Self-link rejected.
        let mut self_links = BTreeMap::new();
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope: "s1".to_owned(),
            observed_at: 10,
            expires_at: 20,
            links: self_links,
        };
        prop_assert!(RouteObservation::decode(&self_obs.encode()).is_none());
    }

    #[test]
    fn topology_changes_reflexive_and_partition_laws(
        links_a in prop::collection::btree_set(("o[0-3]", "p[0-5]"), 0..8),
        links_b in prop::collection::btree_set(("o[0-3]", "p[0-5]"), 0..8),
        down_b in prop::collection::btree_set(("o[0-3]", "p[0-5]"), 0..6),
        stale_a in prop::collection::btree_set("o[0-3]", 0..4),
        stale_b in prop::collection::btree_set("o[0-3]", 0..4)
    ) {
        let topo_a = PartialTopology {
            links: links_a.clone(),
            down: BTreeSet::new(),
            current_observers: BTreeSet::new(),
            stale_observers: stale_a.clone(),
            unobserved: BTreeSet::new(),
        };
        let topo_b = PartialTopology {
            links: links_b.clone(),
            down: down_b,
            current_observers: BTreeSet::new(),
            stale_observers: stale_b.clone(),
            unobserved: BTreeSet::new(),
        };

        // Reflexive diff is always empty.
        prop_assert!(changes(&topo_a, &topo_a).is_empty());
        prop_assert!(changes(&topo_b, &topo_b).is_empty());

        let diff = changes(&topo_a, &topo_b);
        let up_a = topo_a.reachable();
        let up_b = topo_b.reachable();

        // appeared == up_b \ up_a
        let expected_appeared: BTreeSet<_> = up_b.difference(&up_a).cloned().collect();
        prop_assert_eq!(&diff.appeared, &expected_appeared);

        // vanished and lost_sight are disjoint and their union is up_a \ up_b.
        prop_assert!(diff.vanished.is_disjoint(&diff.lost_sight));
        let gone_union: BTreeSet<_> = diff.vanished.union(&diff.lost_sight).cloned().collect();
        let expected_gone: BTreeSet<_> = up_a.difference(&up_b).cloned().collect();
        prop_assert_eq!(gone_union, expected_gone);

        // links_added / links_lost match exact set differences.
        let expected_added: BTreeSet<_> = links_b.difference(&links_a).cloned().collect();
        let expected_lost: BTreeSet<_> = links_a.difference(&links_b).cloned().collect();
        prop_assert_eq!(&diff.links_added, &expected_added);
        prop_assert_eq!(&diff.links_lost, &expected_lost);

        // went_stale == stale_b \ stale_a.
        let expected_stale: BTreeSet<_> = stale_b.difference(&stale_a).cloned().collect();
        prop_assert_eq!(&diff.went_stale, &expected_stale);
    }
}
