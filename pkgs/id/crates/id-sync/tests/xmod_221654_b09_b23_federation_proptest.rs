//! Cross-module property-based tests for
//! `id_sync::federation::slices::b09_anti_entropy` and
//! `id_sync::federation::slices::b23_routing_state`.
//!
//! Covers `b09_anti_entropy` object digest determinism, inventory summary
//! alignment, and `divergence` antisymmetry/identity, plus `b23_routing_state`
//! canonical `RouteObservation` encode/decode round-tripping, malformed input
//! rejection, expiry/TTL arithmetic, and `changes` topology diff antisymmetry.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};

use id_sync::federation::slices::b09_anti_entropy::{
    Inventory, diverged_objects, divergence, object_digest,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, OBSERVATION_DOMAIN, PartialTopology, RouteObservation, changes,
};
use proptest::prelude::*;

fn peer_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,11}".prop_map(String::from)
}

fn link_status() -> impl Strategy<Value = LinkStatus> {
    prop_oneof![Just(LinkStatus::Reachable), Just(LinkStatus::Unreachable)]
}

fn small_inventory() -> impl Strategy<Value = Inventory> {
    prop::collection::btree_map(
        any::<[u8; 32]>(),
        prop::collection::btree_set(any::<[u8; 32]>(), 0..=6),
        0..=6,
    )
    .prop_map(Inventory::from_object_versions)
}

fn partial_topology() -> impl Strategy<Value = PartialTopology> {
    (
        prop::collection::btree_set((peer_id(), peer_id()), 0..=8),
        prop::collection::btree_set((peer_id(), peer_id()), 0..=8),
        prop::collection::btree_set(peer_id(), 0..=6),
        prop::collection::btree_set(peer_id(), 0..=6),
        prop::collection::btree_set(peer_id(), 0..=6),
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
    fn b09_inventory_digest_and_divergence_are_antisymmetric_and_reflexive(
        local in small_inventory(),
        remote in small_inventory(),
    ) {
        // Reflexivity: an inventory never diverges from itself.
        prop_assert!(divergence(&local, &local).is_empty());
        prop_assert!(diverged_objects(&local.summary(), &local.summary()).is_empty());

        // Summary digests match direct object_digest calculation.
        let summary = local.summary();
        prop_assert_eq!(summary.len(), local.object_count());
        for (obj_id, digest) in &summary {
            let versions = local.versions(obj_id).expect("summary object exists");
            prop_assert_eq!(*digest, object_digest(obj_id, versions));
        }

        // Antisymmetry: divergence(local, remote) swaps missing_local/missing_remote
        // with divergence(remote, local) on the exact same sorted object_ids.
        let fwd = divergence(&local, &remote);
        let rev = divergence(&remote, &local);
        let diverged_ids = diverged_objects(&local.summary(), &remote.summary());

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.len(), diverged_ids.len());

        for ((f, r), obj_id) in fwd.iter().zip(rev.iter()).zip(diverged_ids.iter()) {
            prop_assert_eq!(f.object_id, *obj_id);
            prop_assert_eq!(r.object_id, *obj_id);
            prop_assert_eq!(&f.missing_local, &r.missing_remote);
            prop_assert_eq!(&f.missing_remote, &r.missing_local);
            prop_assert_eq!(f.missing_count(), f.missing_local.len() + f.missing_remote.len());
            prop_assert_eq!(f.is_symmetric(), f.missing_local.len() == f.missing_remote.len());
            // A diverged object has versions to transfer exactly when
            // at least one side holds a non-empty version set for it:
            // an object present with an empty set on one side and
            // absent on the other diverges with nothing to transfer.
            let transferable = local.versions(&f.object_id).is_some_and(|v| !v.is_empty())
                || remote.versions(&f.object_id).is_some_and(|v| !v.is_empty());
            prop_assert_eq!(f.missing_count() > 0, transferable);
        }
    }

    #[test]
    fn b23_route_observation_encode_decode_round_trips_and_rejects_malformed(
        observer in peer_id(),
        scope in "[a-z0-9:/_-]{0,20}",
        observed_at in any::<u64>(),
        expires_at in any::<u64>(),
        raw_links in prop::collection::btree_map(peer_id(), link_status(), 0..=8),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        // Canonical observations never contain a self-link.
        let mut links: BTreeMap<String, LinkStatus> = raw_links;
        links.remove(&observer);

        let obs = RouteObservation {
            observer: observer.clone(),
            scope,
            observed_at,
            expires_at,
            links: links.clone(),
        };

        let wire = obs.encode();
        prop_assert!(wire.starts_with(OBSERVATION_DOMAIN));
        prop_assert_eq!(RouteObservation::decode(&wire), Some(obs.clone()));

        // Arithmetic & count invariants.
        prop_assert_eq!(obs.ttl(), expires_at.saturating_sub(observed_at));
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), links.len());
        prop_assert!(obs.is_expired(expires_at));
        if expires_at > 0 {
            prop_assert!(!obs.is_expired(expires_at - 1));
        }

        // Trailing bytes are rejected.
        let mut bad_trailing = wire.clone();
        bad_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(RouteObservation::decode(&bad_trailing), None);

        // Truncated wire bytes are rejected.
        if !wire.is_empty() {
            prop_assert_eq!(RouteObservation::decode(&wire[..wire.len() - 1]), None);
        }

        // Self-link observation fails decode.
        let mut self_links = links;
        self_links.insert(observer.clone(), LinkStatus::Reachable);
        let self_obs = RouteObservation {
            observer,
            scope: obs.scope,
            observed_at,
            expires_at,
            links: self_links,
        };
        prop_assert_eq!(RouteObservation::decode(&self_obs.encode()), None);
    }

    #[test]
    fn b23_topology_changes_is_reflexive_and_link_deltas_are_antisymmetric(
        before in partial_topology(),
        after in partial_topology(),
    ) {
        prop_assert!(changes(&before, &before).is_empty());

        let fwd = changes(&before, &after);
        let rev = changes(&after, &before);

        prop_assert_eq!(&fwd.links_added, &rev.links_lost);
        prop_assert_eq!(&fwd.links_lost, &rev.links_added);

        // Reachable peers are the current observers plus both
        // endpoints of every link in `before.links`.
        let mut expected_reachable: BTreeSet<String> = before.current_observers.clone();
        for (a, b) in &before.links {
            expected_reachable.insert(a.clone());
            expected_reachable.insert(b.clone());
        }
        prop_assert_eq!(before.reachable(), expected_reachable);
    }
}
