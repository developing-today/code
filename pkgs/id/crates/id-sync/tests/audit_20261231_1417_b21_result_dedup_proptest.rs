//! Property-based tests for `b21_result_dedup` coherent result-set
//! deduplication, provenance retention, short-circuit reservation reuse,
//! eviction/expiry invariants, capacity bounds, and policy reauthorization.
//!
//! Refs #4406, #25105.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `ResultSet` deduplicates on stable `ResultId`, retains every distinct
    /// responder's provenance proof, produces an insertion-order-independent
    /// canonical digest, and refuses conflicting body digests without mutation.
    #[test]
    fn result_set_deduplicates_merges_provenance_and_rejects_body_conflicts(
        r1 in any::<[u8; 32]>(),
        r2 in any::<[u8; 32]>(),
        body1 in any::<[u8; 32]>(),
        body2 in any::<[u8; 32]>(),
        alt_body in any::<[u8; 32]>(),
        p1 in any::<[u8; 32]>(),
        p2 in any::<[u8; 32]>(),
        proof1 in prop::collection::vec(any::<u8>(), 1..32),
        proof2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(r1 != r2);
        prop_assume!(p1 != p2);
        prop_assume!(body1 != alt_body);

        let mut set_a = ResultSet::new();
        prop_assert_eq!(set_a.register(r1, body1, p1, proof1.clone()), Registration::New);
        prop_assert_eq!(set_a.register(r1, body1, p2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(set_a.register(r2, body2, p1, proof1.clone()), Registration::New);

        // Reverse insertion order yields identical canonical digest.
        let mut set_b = ResultSet::new();
        prop_assert_eq!(set_b.register(r2, body2, p1, proof1.clone()), Registration::New);
        // First sight of r1 in set_b (only r2 seen so far): New, not Merged —
        // register keys solely on result_id; Merged requires the ID already
        // present with the same body digest.
        prop_assert_eq!(set_b.register(r1, body1, p2, proof2), Registration::New);
        prop_assert_eq!(set_b.register(r1, body1, p1, proof1), Registration::Merged);

        prop_assert_eq!(set_a.len(), 2);
        prop_assert_eq!(set_a.total_provenance_count(), 3);
        prop_assert_eq!(set_a.digest(), set_b.digest());

        let before_digest = set_a.digest();
        prop_assert_eq!(
            set_a.register(r1, alt_body, p2, vec![0xAA]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_a.digest(), before_digest);
        let entry = set_a.get(&r1).unwrap();
        prop_assert_eq!(entry.body_digest, body1);
        prop_assert_eq!(entry.provenance_count(), 2);
        prop_assert!(entry.has_responder(&p1));
        prop_assert!(entry.has_responder(&p2));
    }

    /// In-flight duplicates attach to the existing reservation without starting
    /// fresh work; `complete` enforces reservation matching, idempotency, and
    /// outcome immutability before serving `ShortCircuit::Cached`.
    #[test]
    fn request_coordinator_in_flight_attach_complete_and_idempotency(
        req in any::<[u8; 32]>(),
        resv in any::<[u8; 32]>(),
        other_resv in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 20u64..1_000,
    ) {
        prop_assume!(resv != other_resv);
        prop_assume!(body_a != body_b);

        let mut coord = RequestCoordinator::new(4);
        let expires_at = now + ttl;

        let first = coord.observe(req, resv, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Second sight attaches to original reservation, ignoring other_resv.
        let second = coord.observe(req, other_resv, expires_at, now + 1);
        prop_assert_eq!(
            &second,
            &ShortCircuit::Attached {
                reservation: resv,
                attachments: 1,
            }
        );
        prop_assert!(!second.requires_execution());
        prop_assert!(second.is_short_circuited());

        let mut set_a = ResultSet::new();
        set_a.register(result_id, body_a, peer, vec![1, 2, 3]);
        let mut set_b = ResultSet::new();
        set_b.register(result_id, body_b, peer, vec![4, 5, 6]);

        // Wrong reservation is refused.
        prop_assert_eq!(
            coord.complete(req, other_resv, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );
        // Unknown request is refused.
        let mut unknown_req = req;
        unknown_req[0] ^= 0xFF;
        prop_assert_eq!(
            coord.complete(unknown_req, resv, set_a.clone()),
            Err(DedupError::UnknownWork)
        );

        // First completion succeeds; identical re-completion is idempotent.
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        // Conflicting completion under the same reservation is refused.
        prop_assert_eq!(
            coord.complete(req, resv, set_b),
            Err(DedupError::OutcomeConflict)
        );

        // Subsequent observation returns the cached set.
        let third = coord.observe(req, other_resv, expires_at, now + 2);
        prop_assert_eq!(third, ShortCircuit::Cached { results: set_a });
    }

    /// Evicting cached results preserves the ledger entry through origin expiry
    /// so duplicates receive `ResultEvicted` (never `NewWork`), and transitions
    /// to `Expired` at `expires_at` where `prune` reclaims the slot.
    #[test]
    fn request_coordinator_evict_results_blocks_rerun_until_expiry(
        req in any::<[u8; 32]>(),
        resv in any::<[u8; 32]>(),
        other_resv in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 20u64..1_000,
    ) {
        prop_assume!(resv != other_resv);
        let mut coord = RequestCoordinator::new(2);
        let expires_at = now + ttl;

        prop_assert_eq!(
            coord.observe(req, resv, expires_at, now),
            ShortCircuit::NewWork { reservation: resv }
        );
        // Evicting an in-flight item is a no-op returning false.
        prop_assert!(!coord.evict_results(&req, now + 1));

        prop_assert_eq!(coord.complete(req, resv, ResultSet::new()), Ok(()));
        prop_assert!(coord.evict_results(&req, now + 2));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);

        // Before expiry: ResultEvicted carrying original reservation; re-completing fails.
        prop_assert_eq!(
            coord.observe(req, other_resv, expires_at, now + 3),
            ShortCircuit::ResultEvicted { reservation: resv }
        );
        prop_assert_eq!(
            coord.complete(req, resv, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        // At expiry: Expired, and prune removes the item.
        prop_assert_eq!(
            coord.observe(req, other_resv, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    /// A capacity-bounded coordinator returns `LedgerFull` rather than evicting
    /// live entries, and automatically prunes expired entries on new arrivals.
    #[test]
    fn request_coordinator_capacity_enforces_ledger_full_without_evicting_live(
        req1 in any::<[u8; 32]>(),
        req2 in any::<[u8; 32]>(),
        resv1 in any::<[u8; 32]>(),
        resv2 in any::<[u8; 32]>(),
        now in 10u64..10_000,
        ttl in 10u64..500,
    ) {
        prop_assume!(req1 != req2);
        let mut coord = RequestCoordinator::new(1);
        let exp1 = now + ttl;
        let exp2 = exp1 + ttl;

        prop_assert_eq!(
            coord.observe(req1, resv1, exp1, now),
            ShortCircuit::NewWork { reservation: resv1 }
        );
        prop_assert_eq!(
            coord.observe(req2, resv2, exp2, now + 1),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), 1);

        // Once req1 has expired at exp1, observing req2 prunes req1 and admits req2.
        prop_assert_eq!(
            coord.observe(req2, resv2, exp2, exp1),
            ShortCircuit::NewWork { reservation: resv2 }
        );
        prop_assert_eq!(coord.len(), 1);
    }

    /// `reauthorize` and `ShortCircuit::reauthorized` enforce per-responder
    /// authorization across every provenance proof in a cached result set.
    #[test]
    fn short_circuit_reauthorized_enforces_per_responder_policy(
        result_id in any::<[u8; 32]>(),
        body in any::<[u8; 32]>(),
        p_ok in any::<[u8; 32]>(),
        p_revoked in any::<[u8; 32]>(),
        resv in any::<[u8; 32]>(),
    ) {
        prop_assume!(p_ok != p_revoked);
        let mut results = ResultSet::new();
        results.register(result_id, body, p_ok, vec![1]);
        results.register(result_id, body, p_revoked, vec![2]);

        prop_assert!(reauthorize(&results, |_| true));
        prop_assert!(!reauthorize(&results, |peer| *peer != p_revoked));

        let cached = ShortCircuit::Cached { results: results.clone() };
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|peer| *peer != p_revoked),
            ShortCircuit::ReauthorizationDenied
        );

        // Non-Cached variants pass through unchanged.
        prop_assert_eq!(
            ShortCircuit::NewWork { reservation: resv }.reauthorized(|_| false),
            ShortCircuit::NewWork { reservation: resv }
        );
    }
}
