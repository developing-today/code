//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (Run 107).
//!
//! Covers `ResultSet` registration/provenance-merge/conflict/digest permutation
//! invariance, `RequestCoordinator` lifecycle/capacity/eviction/pruning
//! accounting, and `ShortCircuit::reauthorized` + predicate invariants.
//!
//! Refs #4406

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    /// `ResultSet::digest` and `total_provenance_count` are invariant under
    /// insertion order of distinct results, merging the same `body_digest`
    /// retains responder provenance without duplicating, and a mismatched
    /// `body_digest` returns `ConflictingBody` without mutating the entry.
    #[test]
    fn prop_result_set_order_invariance_and_conflict_rejection(
        items in prop::collection::vec(
            (any::<[u8; 32]>(), any::<[u8; 32]>(), any::<[u8; 32]>(), prop::collection::vec(any::<u8>(), 0..=24)),
            0..=16,
        ),
        alt_responder in any::<[u8; 32]>(),
        alt_proof in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        // Deduplicate by result_id so forward and reverse insert the exact same logical set.
        let mut unique = Vec::new();
        for item in items {
            if !unique.iter().any(|(id, _, _, _): &([u8; 32], [u8; 32], [u8; 32], Vec<u8>)| *id == item.0) {
                unique.push(item);
            }
        }

        let mut fwd = ResultSet::new();
        for (id, body, resp, proof) in &unique {
            prop_assert_eq!(fwd.register(*id, *body, *resp, proof.clone()), Registration::New);
        }

        let mut rev = ResultSet::new();
        for (id, body, resp, proof) in unique.iter().rev() {
            prop_assert_eq!(rev.register(*id, *body, *resp, proof.clone()), Registration::New);
        }

        prop_assert_eq!(fwd.len(), unique.len());
        prop_assert_eq!(fwd.is_empty(), unique.is_empty());
        prop_assert_eq!(fwd.total_provenance_count(), unique.len());
        prop_assert_eq!(fwd.digest(), rev.digest());

        if let Some((id, body, resp, _)) = unique.first() {
            let mut bad_body = *body;
            bad_body[0] ^= 0xFF;
            prop_assert_eq!(
                fwd.register(*id, bad_body, alt_responder, alt_proof.clone()),
                Registration::ConflictingBody
            );
            // Same body digest merges cleanly.
            prop_assert_eq!(
                fwd.register(*id, *body, alt_responder, alt_proof),
                Registration::Merged
            );
            let expected_prov = if alt_responder == *resp { 1 } else { 2 };
            let Some(entry) = fwd.get(id) else {
                return Err(TestCaseError::fail("registered result missing from ResultSet"));
            };
            prop_assert_eq!(entry.provenance_count(), expected_prov);
            prop_assert!(entry.has_responder(resp));
            prop_assert!(entry.has_responder(&alt_responder));
        }
    }

    /// `RequestCoordinator` preserves exact state-count partitioning
    /// (`in_flight + completed + evicted == len <= capacity`), short-circuits
    /// duplicates onto the original reservation, never reruns evicted items,
    /// and only prunes expired items.
    #[test]
    fn prop_coordinator_lifecycle_eviction_and_pruning(
        req_id in any::<[u8; 32]>(),
        res_a in any::<[u8; 32]>(),
        res_b in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        now in 0_u64..=10_000,
        ttl in 1_u64..=5_000,
        dup_count in 1_u32..=5,
    ) {
        prop_assume!(res_a != res_b);
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(coord.capacity(), 4);
        prop_assert!(coord.is_empty());

        let first = coord.observe(req_id, res_a, expires_at, now);
        prop_assert_eq!(first.clone(), ShortCircuit::NewWork { reservation: res_a });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());

        for expected_att in 1..=dup_count {
            let att = coord.observe(req_id, res_b, expires_at, now);
            prop_assert_eq!(
                att.clone(),
                ShortCircuit::Attached {
                    reservation: res_a,
                    attachments: expected_att,
                }
            );
            prop_assert!(!att.requires_execution());
            prop_assert!(att.is_short_circuited());
        }

        let mut results = ResultSet::new();
        results.register(result_id, body_digest, responder, vec![1, 2, 3]);

        prop_assert_eq!(
            coord.complete(req_id, res_b, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));
        prop_assert_eq!(
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count(),
            coord.len()
        );

        let cached = coord.observe(req_id, res_b, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: results.clone() });
        prop_assert!(reauthorize(&results, |peer| *peer == responder));
        prop_assert!(!reauthorize(&results, |peer| *peer != responder));
        prop_assert_eq!(
            cached.clone().reauthorized(|peer| *peer == responder),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|_| false),
            ShortCircuit::ReauthorizationDenied
        );

        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req_id, res_b, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_a }
        );

        // Live item is not pruned before expiry; expired item is pruned at expires_at.
        prop_assert_eq!(coord.prune(now), 0);
        prop_assert_eq!(coord.len(), 1);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    /// A zero-capacity `RequestCoordinator` rejects live new requests with
    /// `LedgerFull` while still rejecting expired requests with `Expired`.
    #[test]
    fn prop_zero_capacity_coordinator_bounds(
        req_id in any::<[u8; 32]>(),
        reservation in any::<[u8; 32]>(),
        now in 1_u64..=10_000,
        delta in 1_u64..=1_000,
    ) {
        let mut coord = RequestCoordinator::new(0);
        let live_res = coord.observe(req_id, reservation, now.saturating_add(delta), now);
        prop_assert_eq!(live_res.clone(), ShortCircuit::LedgerFull);
        prop_assert!(!live_res.requires_execution());
        prop_assert!(coord.is_empty());

        let expired_res = coord.observe(req_id, reservation, now, now);
        prop_assert_eq!(expired_res, ShortCircuit::Expired);
        prop_assert!(coord.is_empty());
    }
}
