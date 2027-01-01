//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (#10210, #4406).

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn result_set_order_independence_merge_and_conflict(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        body_conflict in any::<[u8; 32]>(),
        peer_1 in any::<[u8; 32]>(),
        peer_2 in any::<[u8; 32]>(),
        proof_1 in prop::collection::vec(any::<u8>(), 1..24),
        proof_2 in prop::collection::vec(any::<u8>(), 1..24),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(body_a != body_conflict);
        prop_assume!(peer_1 != peer_2);

        let mut forward = ResultSet::new();
        prop_assert!(forward.is_empty());
        prop_assert_eq!(forward.register(id_a, body_a, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(forward.register(id_a, body_a, peer_2, proof_2.clone()), Registration::Merged);
        prop_assert_eq!(forward.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);

        let mut reverse = ResultSet::new();
        prop_assert_eq!(reverse.register(id_b, body_b, peer_1, proof_1.clone()), Registration::New);
        // First sight of id_a in the reverse order is New, not Merged:
        // production's register returns Merged only when the id already
        // has an entry (b21_result_dedup.rs:185-197). The test's original
        // expectation described order-independent verdicts, which the
        // production verdict order does not provide; the order-independence
        // that DOES hold is in the final state (len / provenance count /
        // digest), asserted below.
        prop_assert_eq!(reverse.register(id_a, body_a, peer_2, proof_2.clone()), Registration::New);
        prop_assert_eq!(reverse.register(id_a, body_a, peer_1, proof_1), Registration::Merged);

        prop_assert_eq!(forward.len(), 2);
        prop_assert_eq!(forward.total_provenance_count(), 3);
        prop_assert_eq!(forward.len(), reverse.len());
        prop_assert_eq!(forward.total_provenance_count(), reverse.total_provenance_count());
        prop_assert_eq!(forward.digest(), reverse.digest());

        let Some(entry_a) = forward.get(&id_a) else {
            return Err(TestCaseError::fail("expected entry for id_a"));
        };
        prop_assert_eq!(entry_a.provenance_count(), 2);
        prop_assert!(entry_a.has_responder(&peer_1));
        prop_assert!(entry_a.has_responder(&peer_2));

        // Conflicting body for existing result_id is refused without mutating provenance or digest.
        let digest_before = forward.digest();
        prop_assert_eq!(
            forward.register(id_a, body_conflict, peer_2, proof_2),
            Registration::ConflictingBody
        );
        prop_assert_eq!(forward.digest(), digest_before);
    }

    #[test]
    fn coordinator_lifecycle_attach_complete_cache_and_evict(
        req_id in any::<[u8; 32]>(),
        res_primary in any::<[u8; 32]>(),
        res_other in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        proof in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(res_primary != res_other);
        prop_assume!(body_a != body_b);

        let mut results_a = ResultSet::new();
        let _ = results_a.register(result_id, body_a, responder, proof.clone());
        let mut results_b = ResultSet::new();
        let _ = results_b.register(result_id, body_b, responder, proof);

        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        // Unknown work cannot be completed.
        prop_assert_eq!(
            coord.complete(req_id, res_primary, results_a.clone()),
            Err(DedupError::UnknownWork)
        );

        // First observation creates NewWork.
        let first = coord.observe(req_id, res_primary, 500, 100);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: res_primary });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Duplicate observation while in-flight attaches and reuses original reservation.
        let attach_1 = coord.observe(req_id, res_other, 500, 110);
        prop_assert_eq!(
            &attach_1,
            &ShortCircuit::Attached {
                reservation: res_primary,
                attachments: 1,
            }
        );
        prop_assert!(attach_1.is_short_circuited());
        prop_assert!(!attach_1.requires_execution());

        let attach_2 = coord.observe(req_id, res_other, 500, 120);
        prop_assert_eq!(
            attach_2,
            ShortCircuit::Attached {
                reservation: res_primary,
                attachments: 2,
            }
        );

        // Wrong reservation fails complete.
        prop_assert_eq!(
            coord.complete(req_id, res_other, results_a.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Completing with matching reservation transitions to Completed; same set is idempotent, different set conflicts.
        prop_assert_eq!(coord.complete(req_id, res_primary, results_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_primary, results_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_primary, results_b), Err(DedupError::OutcomeConflict));
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        // Observing after completion returns Cached.
        let cached = coord.observe(req_id, res_other, 500, 150);
        prop_assert_eq!(cached, ShortCircuit::Cached { results: results_a.clone() });

        // Evicting cached results transitions to Evicted; subsequent observe reports ResultEvicted and never reruns.
        prop_assert!(coord.evict_results(&req_id, 200));
        prop_assert!(!coord.evict_results(&req_id, 200));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req_id, res_other, 500, 210),
            ShortCircuit::ResultEvicted { reservation: res_primary }
        );
        prop_assert_eq!(coord.complete(req_id, res_primary, results_a), Err(DedupError::OutcomeConflict));
    }

    #[test]
    fn coordinator_capacity_expiry_and_prune_invariants(
        req_a in any::<[u8; 32]>(),
        req_b in any::<[u8; 32]>(),
        res_a in any::<[u8; 32]>(),
        res_b in any::<[u8; 32]>(),
        now in 10u64..10_000u64,
        ttl in 1u64..1_000u64,
    ) {
        prop_assume!(req_a != req_b);
        let expires_a = now.saturating_add(ttl);
        let expires_b = expires_a.saturating_add(ttl);

        let mut coord = RequestCoordinator::new(1);
        // Expired on arrival is rejected immediately.
        prop_assert_eq!(coord.observe(req_a, res_a, now, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        prop_assert_eq!(
            coord.observe(req_a, res_a, expires_a, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        // At capacity with live entry, req_b is refused.
        prop_assert_eq!(coord.observe(req_b, res_b, expires_b, now), ShortCircuit::LedgerFull);

        // Live state sum invariant holds.
        prop_assert_eq!(
            coord
                .in_flight_count()
                .saturating_add(coord.completed_count())
                .saturating_add(coord.evicted_count()),
            coord.len()
        );

        // Pruning before expires_a removes nothing; pruning at expires_a removes req_a.
        prop_assert_eq!(coord.prune(expires_a.saturating_sub(1)), 0);
        prop_assert_eq!(coord.prune(expires_a), 1);
        prop_assert!(coord.is_empty());

        // Now req_b fits cleanly.
        prop_assert_eq!(
            coord.observe(req_b, res_b, expires_b, expires_a),
            ShortCircuit::NewWork { reservation: res_b }
        );
    }

    #[test]
    fn reauthorize_enforces_all_responders_and_preserves_other_verdicts(
        id_a in any::<[u8; 32]>(),
        id_b in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        allowed_peer in any::<[u8; 32]>(),
        denied_peer in any::<[u8; 32]>(),
        reservation in any::<[u8; 32]>(),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(allowed_peer != denied_peer);

        let mut allowed_only = ResultSet::new();
        let _ = allowed_only.register(id_a, body_a, allowed_peer, vec![1, 2, 3]);
        prop_assert!(reauthorize(&allowed_only, |peer| *peer == allowed_peer));
        prop_assert_eq!(
            ShortCircuit::Cached {
                results: allowed_only.clone(),
            }
            .reauthorized(|peer| *peer == allowed_peer),
            ShortCircuit::Cached { results: allowed_only }
        );

        let mut mixed = ResultSet::new();
        let _ = mixed.register(id_a, body_a, allowed_peer, vec![1]);
        let _ = mixed.register(id_b, body_b, denied_peer, vec![2]);
        prop_assert!(!reauthorize(&mixed, |peer| *peer == allowed_peer));
        prop_assert_eq!(
            ShortCircuit::Cached { results: mixed }.reauthorized(|peer| *peer == allowed_peer),
            ShortCircuit::ReauthorizationDenied
        );

        // Non-Cached variants pass through unchanged.
        prop_assert_eq!(
            ShortCircuit::NewWork { reservation }.reauthorized(|_| false),
            ShortCircuit::NewWork { reservation }
        );
        prop_assert_eq!(
            ShortCircuit::Expired.reauthorized(|_| false),
            ShortCircuit::Expired
        );
    }
}
