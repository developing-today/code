//! Property-based audit tests for `negative_cache`, `b21_result_dedup`,
//! and `b23_routing_state`.
//!
//! Crate Audit 1A (`id-sync`) — `2026-12-24T19:08:19Z` (producer-complete, statically audited).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use id_sync::federation::slices::b23_routing_state::{
    LinkStatus, PartialTopology, RouteObservation, changes,
};
use id_sync::negative_cache::{MAX_NEGATIVE_CACHE_BYTES, NegativeResolutionCache};
use proptest::prelude::*;

proptest! {
    #[test]
    fn negative_cache_ttl_saturation_zero_ttl_and_pruning_invariants(
        keys in prop::collection::hash_set(any::<[u8; 32]>(), 1..12),
        now in 0u64..100_000,
        ttl in 1u64..5_000,
    ) {
        let mut cache = NegativeResolutionCache::new();
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);
        prop_assert_eq!(cache.remaining_budget_bytes(), MAX_NEGATIVE_CACHE_BYTES);

        let key_list: Vec<[u8; 32]> = keys.into_iter().collect();
        for key in &key_list {
            cache.insert(*key, now, ttl);
        }
        prop_assert_eq!(cache.entry_count(), key_list.len());
        prop_assert!(cache.payload_bytes() <= cache.budget_bytes());
        prop_assert_eq!(
            cache.payload_bytes() + cache.remaining_budget_bytes(),
            cache.budget_bytes()
        );

        // Zero-TTL insert removes an existing key rather than retaining it.
        cache.insert(key_list[0], now, 0);
        prop_assert!(!cache.contains(&key_list[0], now));
        prop_assert_eq!(cache.entry_count(), key_list.len() - 1);

        // Advancing time to expiry prunes all remaining entries cleanly.
        let expired_now = now.saturating_add(ttl);
        let pruned = cache.prune_expired(expired_now);
        prop_assert_eq!(pruned, key_list.len() - 1);
        prop_assert!(cache.is_empty());
        prop_assert_eq!(cache.payload_bytes(), 0);

        // Saturation near u64::MAX never panics or wraps.
        cache.insert(key_list[0], u64::MAX - 5, 100);
        prop_assert!(cache.contains(&key_list[0], u64::MAX - 1));
        cache.clear();
        prop_assert!(cache.is_empty());
    }

    #[test]
    fn b21_result_set_crdt_commutativity_conflict_and_coordinator_bounds(
        res_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_1 in any::<[u8; 32]>(),
        peer_2 in any::<[u8; 32]>(),
        proof_1 in prop::collection::vec(any::<u8>(), 1..32),
        proof_2 in prop::collection::vec(any::<u8>(), 1..32),
        req_1 in any::<[u8; 32]>(),
        req_2 in any::<[u8; 32]>(),
        rsv_1 in any::<[u8; 32]>(),
        rsv_2 in any::<[u8; 32]>(),
        now in 100u64..10_000,
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_1 != peer_2);
        prop_assume!(req_1 != req_2);
        prop_assume!(rsv_1 != rsv_2);

        // CRDT merge commutativity: registering distinct responders in either order
        // yields identical canonical ResultSet and digest.
        let mut set_ab = ResultSet::new();
        prop_assert_eq!(
            set_ab.register(res_id, body_a, peer_1, proof_1.clone()),
            Registration::New
        );
        prop_assert_eq!(
            set_ab.register(res_id, body_a, peer_2, proof_2.clone()),
            Registration::Merged
        );

        let mut set_ba = ResultSet::new();
        prop_assert_eq!(
            set_ba.register(res_id, body_a, peer_2, proof_2),
            Registration::New
        );
        prop_assert_eq!(
            set_ba.register(res_id, body_a, peer_1, proof_1.clone()),
            Registration::Merged
        );

        prop_assert_eq!(&set_ab, &set_ba);
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(set_ab.total_provenance_count(), 2);

        // Conflicting body digest for an existing result_id is rejected without mutating state.
        let digest_before = set_ab.digest();
        prop_assert_eq!(
            set_ab.register(res_id, body_b, peer_1, proof_1),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_ab.digest(), digest_before);

        // RequestCoordinator capacity=1 enforces LedgerFull, Attachment, Completion, and Reauthorization.
        let mut coord = RequestCoordinator::new(1);
        let expires_at = now.saturating_add(50);
        prop_assert_eq!(
            coord.observe(req_1, rsv_1, expires_at, now),
            ShortCircuit::NewWork { reservation: rsv_1 }
        );
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Duplicate while in-flight attaches to original reservation.
        prop_assert_eq!(
            coord.observe(req_1, rsv_2, expires_at, now),
            ShortCircuit::Attached {
                reservation: rsv_1,
                attachments: 1,
            }
        );

        // Distinct request while full returns LedgerFull.
        prop_assert_eq!(
            coord.observe(req_2, rsv_2, expires_at, now),
            ShortCircuit::LedgerFull
        );

        // Wrong reservation cannot complete work.
        prop_assert_eq!(
            coord.complete(req_1, rsv_2, set_ab.clone()),
            Err(DedupError::ReservationMismatch)
        );
        coord
            .complete(req_1, rsv_1, set_ab.clone())
            .expect("complete with matching reservation");
        prop_assert_eq!(coord.completed_count(), 1);

        // Cached short-circuit enforces reauthorization predicate.
        let cached = coord.observe(req_1, rsv_2, expires_at, now);
        prop_assert_eq!(cached.clone().reauthorized(|_| true), cached.clone());
        prop_assert_eq!(
            cached.reauthorized(|_| false),
            ShortCircuit::ReauthorizationDenied
        );

        // Eviction preserves ledger tombstone so work never reruns.
        prop_assert!(coord.evict_results(&req_1, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req_1, rsv_2, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: rsv_1 }
        );
    }

    #[test]
    fn b23_route_observation_roundtrip_truncation_and_topology_changes(
        observed_at in 0u64..100_000,
        ttl in 0u64..50_000,
        link_states in prop::collection::btree_map("[a-z]{1,6}", any::<bool>(), 0..8),
    ) {
        let links: BTreeMap<String, LinkStatus> = link_states
            .into_iter()
            .map(|(k, up)| {
                (
                    k,
                    if up {
                        LinkStatus::Reachable
                    } else {
                        LinkStatus::Unreachable
                    },
                )
            })
            .collect();

        let obs = RouteObservation {
            observer: "obs-1".to_owned(),
            scope: "world:alpha".to_owned(),
            observed_at,
            expires_at: observed_at.saturating_add(ttl),
            links: links.clone(),
        };
        prop_assert_eq!(obs.ttl(), ttl);
        prop_assert_eq!(obs.reachable_count() + obs.unreachable_count(), links.len());
        prop_assert!(obs.is_expired(obs.expires_at));
        if ttl > 0 {
            prop_assert!(!obs.is_expired(observed_at));
        }

        let wire = obs.encode();
        let decoded = RouteObservation::decode(&wire).expect("valid route observation decodes");
        prop_assert_eq!(decoded, obs);

        // Truncated wire frames must never panic and must return None.
        if !wire.is_empty() {
            prop_assert!(RouteObservation::decode(&wire[..wire.len() - 1]).is_none());
        }

        // Self-diff of any PartialTopology is empty.
        let mut topo = PartialTopology::default();
        topo.current_observers.insert("obs-1".to_owned());
        for (peer, status) in &links {
            match status {
                LinkStatus::Reachable => {
                    topo.links.insert(("obs-1".to_owned(), peer.clone()));
                }
                LinkStatus::Unreachable => {
                    topo.down.insert(("obs-1".to_owned(), peer.clone()));
                }
            }
        }
        prop_assert!(changes(&topo, &topo).is_empty());
    }
}
