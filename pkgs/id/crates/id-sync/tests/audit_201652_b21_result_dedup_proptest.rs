//! Property-based tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Covers `ResultSet` order-independent canonical digest, multi-responder
//! provenance merging, `ConflictingBody` refusal, `RequestCoordinator`
//! in-flight attachment, idempotent completion vs. `ReservationMismatch` /
//! `OutcomeConflict`, `reauthorized` policy gating, `evict_results` non-rerun
//! guarantees, expiry pruning, and `LedgerFull` capacity bounds.
//!
//! Refs #10210, #9106.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ResultSet::digest` is invariant to insertion order, merges distinct
    /// responders under matching body digests, and refuses conflicting bodies
    /// without altering the digest.
    #[test]
    fn prop_result_set_order_independence_merge_and_conflict(
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        body1 in any::<[u8; 32]>(),
        body2 in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        proof1 in prop::collection::vec(any::<u8>(), 1..=24),
        proof2 in prop::collection::vec(any::<u8>(), 1..=24),
    ) {
        prop_assume!(r1 != r2);
        prop_assume!(p1 != p2);

        let mut fwd = ResultSet::new();
        prop_assert_eq!(fwd.register(r1, body1, p1, proof1.clone()), Registration::New);
        prop_assert_eq!(fwd.register(r1, body1, p2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(fwd.register(r2, body2, p1, proof1.clone()), Registration::New);

        let mut rev = ResultSet::new();
        prop_assert_eq!(rev.register(r2, body2, p1, proof1), Registration::New);
        prop_assert_eq!(rev.register(r1, body1, p2, proof2), Registration::Merged);
        prop_assert_eq!(rev.register(r1, body1, p1, vec![0_u8; 4]), Registration::Merged);

        // Re-check canonical order-independence with identical proofs.
        let mut rev_exact = ResultSet::new();
        rev_exact.register(r2, body2, p1, fwd.get(&r2).map_or_else(Vec::new, |e| e.provenance.get(&p1).cloned().unwrap_or_default()));
        rev_exact.register(r1, body1, p2, fwd.get(&r1).map_or_else(Vec::new, |e| e.provenance.get(&p2).cloned().unwrap_or_default()));
        rev_exact.register(r1, body1, p1, fwd.get(&r1).map_or_else(Vec::new, |e| e.provenance.get(&p1).cloned().unwrap_or_default()));

        prop_assert_eq!(fwd.len(), 2);
        prop_assert_eq!(fwd.total_provenance_count(), 3);
        prop_assert_eq!(fwd.digest(), rev_exact.digest());

        let before_conflict = fwd.digest();
        let mut bad_body = body1;
        bad_body[0] ^= 0xFF;
        prop_assert_eq!(
            fwd.register(r1, bad_body, p2, vec![9_u8; 4]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(fwd.digest(), before_conflict);
    }

    /// `RequestCoordinator` attaches duplicates onto the original reservation,
    /// enforces completion idempotency and conflict detection, reauthorizes
    /// cached responses, preserves `ResultEvicted` without rerunning, and
    /// refuses new work with `LedgerFull` when saturated with live entries.
    #[test]
    fn prop_coordinator_lifecycle_reauth_evict_and_capacity(
        req_a in any::<[u8; 32]>(),
        resv_a in any::<[u8; 32]>(),
        resv_other in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        now in 10_u64..1_000_u64,
        ttl in 10_u64..200_u64,
    ) {
        prop_assume!(resv_a != resv_other);
        let mut req_b = req_a;
        req_b[0] ^= 0xFF;
        let expires_at = now + ttl;

        let mut coord = RequestCoordinator::new(1);

        // Already-expired observation never enters the ledger.
        prop_assert_eq!(coord.observe(req_a, resv_a, now, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        let first = coord.observe(req_a, resv_a, expires_at, now);
        prop_assert_eq!(first.clone(), ShortCircuit::NewWork { reservation: resv_a });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Capacity 1 is full of a live item: a distinct request gets LedgerFull.
        prop_assert_eq!(
            coord.observe(req_b, resv_other, expires_at, now),
            ShortCircuit::LedgerFull
        );

        // Duplicate attaches to original reservation, never minting a fresh one.
        let attached = coord.observe(req_a, resv_other, expires_at, now);
        prop_assert_eq!(
            attached.clone(),
            ShortCircuit::Attached {
                reservation: resv_a,
                attachments: 1,
            }
        );
        prop_assert!(attached.is_short_circuited());

        let mut results = ResultSet::new();
        results.register(result_id, body, responder, vec![1, 2, 3]);

        prop_assert_eq!(
            coord.complete(req_b, resv_a, results.clone()),
            Err(DedupError::UnknownWork)
        );
        prop_assert_eq!(
            coord.complete(req_a, resv_other, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_a, resv_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_a, resv_a, results.clone()), Ok(()));
        prop_assert_eq!(
            coord.complete(req_a, resv_a, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.completed_count(), 1);

        let cached = coord.observe(req_a, resv_other, expires_at, now);
        prop_assert_eq!(cached.clone().reauthorized(|_| true), cached);
        prop_assert_eq!(
            coord.observe(req_a, resv_other, expires_at, now)
                .reauthorized(|p| *p != responder),
            ShortCircuit::ReauthorizationDenied
        );

        prop_assert!(coord.evict_results(&req_a, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req_a, resv_other, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv_a }
        );
        prop_assert_eq!(
            coord.complete(req_a, resv_a, results),
            Err(DedupError::OutcomeConflict)
        );

        // At expiry, observe reports Expired and prune removes the item.
        prop_assert_eq!(
            coord.observe(req_a, resv_other, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
