//! Property-based and boundary tests for `federation::slices::b21_result_dedup`.
//!
//! Verifies coherent `ResultSet` deduplication, provenance retention, body
//! conflict refusal, order-insensitive coherent-set digests, in-flight
//! attachment and reservation reuse, policy reauthorization, eviction/expiry
//! non-rerun guarantees, and bounded ledger capacity enforcement.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn result_set_deduplicates_merges_provenance_and_rejects_body_conflicts(
        id_a in any::<ResultId>(),
        id_b in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        body_conflict in any::<[u8; 32]>(),
        peer_1 in any::<PeerKey>(),
        peer_2 in any::<PeerKey>(),
        proof_1 in prop::collection::vec(any::<u8>(), 1..32),
        proof_2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(peer_1 != peer_2);
        prop_assume!(body_a != body_conflict);

        let mut set1 = ResultSet::new();
        prop_assert!(set1.is_empty());
        prop_assert_eq!(set1.register(id_a, body_a, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set1.register(id_a, body_a, peer_2, proof_2.clone()), Registration::Merged);
        prop_assert_eq!(set1.register(id_a, body_conflict, peer_2, proof_2.clone()), Registration::ConflictingBody);
        prop_assert_eq!(set1.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);

        prop_assert_eq!(set1.len(), 2);
        prop_assert_eq!(set1.total_provenance_count(), 3);
        if let Some(entry_a) = set1.get(&id_a) {
            prop_assert_eq!(entry_a.body_digest, body_a);
            prop_assert_eq!(entry_a.provenance_count(), 2);
            prop_assert!(entry_a.has_responder(&peer_1));
            prop_assert!(entry_a.has_responder(&peer_2));
        } else {
            prop_assert!(false);
        }

        // Insertion order does not affect canonical digest.
        let mut set2 = ResultSet::new();
        prop_assert_eq!(set2.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set2.register(id_a, body_a, peer_2, proof_2), Registration::New);
        prop_assert_eq!(set2.register(id_a, body_a, peer_1, proof_1), Registration::Merged);
        prop_assert_eq!(set1.digest(), set2.digest());
    }

    #[test]
    fn coordinator_attaches_in_flight_caches_completed_and_enforces_reauthorization(
        req_id in any::<RequestId>(),
        res_orig in any::<ReservationId>(),
        res_other in any::<ReservationId>(),
        result_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_ok in any::<PeerKey>(),
        peer_revoked in any::<PeerKey>(),
        now in 10u64..100_000u64,
    ) {
        prop_assume!(res_orig != res_other);
        prop_assume!(body_a != body_b);
        prop_assume!(peer_ok != peer_revoked);

        let expires_at = now.saturating_add(500);
        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        let first = coord.observe(req_id, res_orig, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: res_orig });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        let second = coord.observe(req_id, res_other, expires_at, now);
        prop_assert_eq!(
            &second,
            &ShortCircuit::Attached {
                reservation: res_orig,
                attachments: 1,
            }
        );
        prop_assert!(!second.requires_execution());
        prop_assert!(second.is_short_circuited());

        let mut results = ResultSet::new();
        results.register(result_id, body_a, peer_ok, vec![1, 2]);
        results.register(result_id, body_a, peer_revoked, vec![3, 4]);

        prop_assert_eq!(
            coord.complete(req_id, res_other, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id, res_orig, results.clone()), Ok(()));
        // Idempotent completion with identical ResultSet succeeds.
        prop_assert_eq!(coord.complete(req_id, res_orig, results.clone()), Ok(()));
        prop_assert_eq!(coord.completed_count(), 1);
        prop_assert_eq!(coord.in_flight_count(), 0);

        let mut diff_results = ResultSet::new();
        diff_results.register(result_id, body_b, peer_ok, vec![9]);
        prop_assert_eq!(
            coord.complete(req_id, res_orig, diff_results),
            Err(DedupError::OutcomeConflict)
        );

        let cached = coord.observe(req_id, res_other, expires_at, now);
        prop_assert!(cached.is_short_circuited());
        prop_assert!(reauthorize(&results, |_| true));
        prop_assert!(!reauthorize(&results, |p| *p != peer_revoked));
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != peer_revoked),
            ShortCircuit::ReauthorizationDenied
        );
    }

    #[test]
    fn coordinator_eviction_and_expiry_never_rerun_completed_work(
        req_id in any::<RequestId>(),
        res_orig in any::<ReservationId>(),
        res_retry in any::<ReservationId>(),
        now in 10u64..100_000u64,
    ) {
        let expires_at = now.saturating_add(200);
        let mut coord = RequestCoordinator::new(2);
        prop_assert_eq!(
            coord.observe(req_id, res_orig, expires_at, now),
            ShortCircuit::NewWork { reservation: res_orig }
        );
        prop_assert_eq!(coord.complete(req_id, res_orig, ResultSet::new()), Ok(()));
        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert_eq!(coord.evicted_count(), 1);

        let evicted = coord.observe(req_id, res_retry, expires_at, now);
        prop_assert_eq!(&evicted, &ShortCircuit::ResultEvicted { reservation: res_orig });
        prop_assert!(!evicted.requires_execution());
        prop_assert!(!evicted.is_short_circuited());

        prop_assert_eq!(
            coord.complete(req_id, res_orig, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        let expired = coord.observe(req_id, res_retry, expires_at, expires_at);
        prop_assert_eq!(expired, ShortCircuit::Expired);
    }

    #[test]
    fn coordinator_capacity_full_refuses_until_expired_items_pruned(
        req_a in any::<RequestId>(),
        req_b in any::<RequestId>(),
        res_a in any::<ReservationId>(),
        res_b in any::<ReservationId>(),
        now in 10u64..100_000u64,
    ) {
        prop_assume!(req_a != req_b);
        let exp_a = now.saturating_add(50);
        let exp_b = now.saturating_add(200);
        let mut coord = RequestCoordinator::new(1);

        prop_assert_eq!(
            coord.observe(req_a, res_a, exp_a, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(
            coord.observe(req_b, res_b, exp_b, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), 1);

        // Once req_a expires, observe prunes it and admits req_b.
        prop_assert_eq!(
            coord.observe(req_b, res_b, exp_b, exp_a),
            ShortCircuit::NewWork { reservation: res_b }
        );
        prop_assert_eq!(coord.len(), 1);
    }
}

#[test]
fn unknown_work_and_eviction_boundaries() {
    let mut coord = RequestCoordinator::new(2);
    let req = [5u8; 32];
    let res = [6u8; 32];

    assert_eq!(
        coord.complete(req, res, ResultSet::new()),
        Err(DedupError::UnknownWork)
    );
    assert!(!coord.evict_results(&req, 10));
    assert_eq!(coord.observe(req, res, 10, 10), ShortCircuit::Expired);

    assert_eq!(
        coord.observe(req, res, 100, 10),
        ShortCircuit::NewWork { reservation: res }
    );
    // In-flight items cannot be result-evicted.
    assert!(!coord.evict_results(&req, 10));
    assert_eq!(coord.prune(100), 1);
    assert!(coord.is_empty());
}
