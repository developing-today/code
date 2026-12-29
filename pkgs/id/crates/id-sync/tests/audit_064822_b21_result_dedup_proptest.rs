//! Property-based tests for `federation::slices::b21_result_dedup`.
//!
//! Run 98 (`id-sync-audit-064822-b21-result-dedup-v1`) — strictly additive
//! invariants for `ResultSet` deduplication/provenance merging/digest order
//! independence, `RequestCoordinator` lifecycle/eviction/capacity/pruning, and
//! `reauthorize` / `ShortCircuit::reauthorized`.
//! Refs #10210, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn bytes32(seed: u8) -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = seed;
    out[31] = seed.wrapping_mul(23).wrapping_add(9);
    out
}

proptest! {
    #[test]
    fn result_set_dedup_provenance_merge_and_conflict(
        res_id_seed in any::<u8>(),
        body_a_seed in any::<u8>(),
        body_b_seed in any::<u8>(),
        peer_a_seed in 0u8..128u8,
        peer_b_seed in 128u8..=255u8,
        proof_a in prop::collection::vec(any::<u8>(), 0..=16),
        proof_b in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let result_id: ResultId = bytes32(res_id_seed);
        let body_a = bytes32(body_a_seed);
        let body_b = bytes32(body_b_seed);
        let peer_a: PeerKey = bytes32(peer_a_seed);
        let peer_b: PeerKey = bytes32(peer_b_seed);

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.len(), 0);
        prop_assert_eq!(set.total_provenance_count(), 0);

        prop_assert_eq!(set.register(result_id, body_a, peer_a, proof_a), Registration::New);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);

        // Same body from second responder merges provenance
        prop_assert_eq!(set.register(result_id, body_a, peer_b, proof_b.clone()), Registration::Merged);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);
        let entry = set.get(&result_id).unwrap();
        prop_assert_eq!(entry.provenance_count(), 2);
        prop_assert!(entry.has_responder(&peer_a));
        prop_assert!(entry.has_responder(&peer_b));

        let digest_before = set.digest();
        if body_a_seed != body_b_seed {
            prop_assert_eq!(
                set.register(result_id, body_b, peer_b, proof_b),
                Registration::ConflictingBody
            );
            prop_assert_eq!(set.digest(), digest_before);
            prop_assert_eq!(set.get(&result_id).unwrap().body_digest, body_a);
        }
    }

    #[test]
    fn result_set_digest_is_insertion_order_independent(
        items in prop::collection::vec((0u8..32u8, any::<u8>(), 0u8..16u8), 1..=8),
    ) {
        // Deduplicate by result_id so there are no body conflicts across permutations
        let mut unique = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for (rid, body, peer) in items {
            if seen.insert(rid) {
                unique.push((bytes32(rid), bytes32(body), bytes32(peer), vec![rid, peer]));
            }
        }

        let mut fwd = ResultSet::new();
        for (rid, body, peer, proof) in &unique {
            fwd.register(*rid, *body, *peer, proof.clone());
        }

        let mut rev = ResultSet::new();
        for (rid, body, peer, proof) in unique.iter().rev() {
            rev.register(*rid, *body, *peer, proof.clone());
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.digest(), rev.digest());
    }

    #[test]
    fn coordinator_lifecycle_attach_complete_evict_and_reauthorize(
        req_seed in 0u8..128u8,
        other_req_seed in 128u8..=255u8,
        resv_seed in 0u8..128u8,
        wrong_resv_seed in 128u8..=255u8,
        now in 0u64..10_000u64,
        ttl in 1u64..10_000u64,
        peer_seed in any::<u8>(),
    ) {
        let req: RequestId = bytes32(req_seed);
        let other_req: RequestId = bytes32(other_req_seed);
        let resv: ReservationId = bytes32(resv_seed);
        let wrong_resv: ReservationId = bytes32(wrong_resv_seed);
        let peer: PeerKey = bytes32(peer_seed);
        let expires_at = now.saturating_add(ttl);

        let mut coord = RequestCoordinator::new(1);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 1);

        // First sight starts new work
        let first = coord.observe(req, resv, expires_at, now);
        prop_assert_eq!(first.clone(), ShortCircuit::NewWork { reservation: resv });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Capacity=1 rejects distinct live request as LedgerFull
        prop_assert_eq!(
            coord.observe(other_req, wrong_resv, expires_at, now),
            ShortCircuit::LedgerFull
        );

        // In-flight duplicate attaches to existing reservation
        let second = coord.observe(req, wrong_resv, expires_at, now);
        prop_assert_eq!(second.clone(), ShortCircuit::Attached { reservation: resv, attachments: 1 });
        prop_assert!(second.is_short_circuited());
        prop_assert!(!second.requires_execution());

        // Wrong reservation or unknown request rejected on complete
        let mut results = ResultSet::new();
        results.register(bytes32(1), bytes32(2), peer, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(other_req, resv, results.clone()),
            Err(DedupError::UnknownWork)
        );
        prop_assert_eq!(
            coord.complete(req, wrong_resv, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Complete succeeds and is idempotent for identical results
        prop_assert_eq!(coord.complete(req, resv, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv, results.clone()), Ok(()));
        prop_assert_eq!(coord.completed_count(), 1);

        // Different results under same reservation -> OutcomeConflict
        let mut other_results = ResultSet::new();
        other_results.register(bytes32(9), bytes32(10), peer, vec![9]);
        prop_assert_eq!(
            coord.complete(req, resv, other_results),
            Err(DedupError::OutcomeConflict)
        );

        // Observe returns Cached; reauthorize gates on responder policy
        let cached = coord.observe(req, wrong_resv, expires_at, now);
        prop_assert!(cached.is_short_circuited());
        prop_assert!(reauthorize(&results, |p| *p == peer));
        prop_assert!(!reauthorize(&results, |p| *p != peer));
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == peer),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != peer),
            ShortCircuit::ReauthorizationDenied
        );

        // Evict results -> ResultEvicted, never rerun, and complete returns OutcomeConflict
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, wrong_resv, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv }
        );
        prop_assert_eq!(
            coord.complete(req, resv, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        // At expiry -> Expired, and prune removes the item
        prop_assert_eq!(
            coord.observe(req, resv, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
