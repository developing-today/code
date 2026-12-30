//! Property-based tests for [`id_sync::federation::slices::b21_result_dedup`].
//!
//! Covers [`ResultSet`] deduplication, provenance merging, body-digest
//! contradiction refusal, order-independent canonical digests, and
//! [`RequestCoordinator`] short-circuiting, reservation reuse, eviction,
//! expiry, and capacity/pruning invariants.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_merges_provenance_refuses_conflict_and_is_order_independent(
        result_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<PeerKey>(),
        peer_b in any::<PeerKey>(),
        proof_a in prop::collection::vec(any::<u8>(), 0..=48),
        proof_b in prop::collection::vec(any::<u8>(), 0..=48),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_a != peer_b);

        let mut set_ab = ResultSet::new();
        prop_assert!(set_ab.is_empty());
        prop_assert_eq!(set_ab.len(), 0);
        prop_assert_eq!(set_ab.total_provenance_count(), 0);

        prop_assert_eq!(
            set_ab.register(result_id, body_a, peer_a, proof_a.clone()),
            Registration::New
        );
        prop_assert_eq!(
            set_ab.register(result_id, body_a, peer_b, proof_b.clone()),
            Registration::Merged
        );
        prop_assert_eq!(set_ab.len(), 1);
        prop_assert_eq!(set_ab.total_provenance_count(), 2);

        let digest_before_conflict = set_ab.digest();
        prop_assert_eq!(
            set_ab.register(result_id, body_b, peer_a, vec![0xFF]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_ab.digest(), digest_before_conflict);
        prop_assert_eq!(set_ab.total_provenance_count(), 2);

        let Some(entry) = set_ab.get(&result_id) else {
            return Err(TestCaseError::fail("registered result must be retrievable"));
        };
        prop_assert_eq!(entry.provenance_count(), 2);
        prop_assert!(entry.has_responder(&peer_a));
        prop_assert!(entry.has_responder(&peer_b));

        // Reversed responder insertion order must produce identical canonical digest.
        let mut set_ba = ResultSet::new();
        prop_assert_eq!(
            set_ba.register(result_id, body_a, peer_b, proof_b),
            Registration::New
        );
        prop_assert_eq!(
            set_ba.register(result_id, body_a, peer_a, proof_a),
            Registration::Merged
        );
        prop_assert_eq!(set_ab.digest(), set_ba.digest());
        prop_assert_eq!(set_ab, set_ba);
    }

    #[test]
    fn coordinator_lifecycle_attach_complete_evict_and_expire(
        req in any::<RequestId>(),
        unknown_req in any::<RequestId>(),
        res_a in any::<ReservationId>(),
        res_b in any::<ReservationId>(),
        result_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer in any::<PeerKey>(),
        now in 0u64..=100_000u64,
        ttl in 2u64..=10_000u64,
        extra_dups in 1u32..=8u32,
    ) {
        prop_assume!(req != unknown_req);
        prop_assume!(res_a != res_b);
        prop_assume!(body_a != body_b);

        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        prop_assert_eq!(
            coord.observe(req, res_a, expires_at, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(coord.in_flight_count(), 1);

        for expected_att in 1..=extra_dups {
            prop_assert_eq!(
                coord.observe(req, res_b, expires_at, now),
                ShortCircuit::Attached {
                    reservation: res_a,
                    attachments: expected_att,
                }
            );
        }

        let mut results_a = ResultSet::new();
        let _ = results_a.register(result_id, body_a, peer, vec![1, 2, 3]);
        let mut results_b = ResultSet::new();
        let _ = results_b.register(result_id, body_b, peer, vec![4, 5, 6]);

        prop_assert_eq!(
            coord.complete(unknown_req, res_a, results_a.clone()),
            Err(DedupError::UnknownWork)
        );
        prop_assert_eq!(
            coord.complete(req, res_b, results_a.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, res_a, results_a.clone()), Ok(()));
        // Idempotent re-completion with identical results succeeds.
        prop_assert_eq!(coord.complete(req, res_a, results_a.clone()), Ok(()));
        // Conflicting completion is refused.
        prop_assert_eq!(
            coord.complete(req, res_a, results_b),
            Err(DedupError::OutcomeConflict)
        );

        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);
        prop_assert_eq!(
            coord.observe(req, res_b, expires_at, now),
            ShortCircuit::Cached { results: results_a }
        );

        // Evicting cached results retains ledger entry and prevents rerun.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, res_b, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_a }
        );

        // At expiry, observe reports Expired and never reruns.
        prop_assert_eq!(
            coord.observe(req, res_b, expires_at, expires_at),
            ShortCircuit::Expired
        );
    }

    #[test]
    fn coordinator_refuses_when_full_of_live_items_and_recovers_after_expiry(
        requests in prop::collection::btree_set(any::<RequestId>(), 3..=6),
        res in any::<ReservationId>(),
        now in 0u64..=10_000u64,
        ttl in 1u64..=1_000u64,
    ) {
        let reqs: Vec<RequestId> = requests.into_iter().collect();
        let cap = reqs.len() - 1;
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(cap);

        for req in reqs.iter().take(cap) {
            prop_assert_eq!(
                coord.observe(*req, res, expires_at, now),
                ShortCircuit::NewWork { reservation: res }
            );
        }
        prop_assert_eq!(coord.len(), cap);

        let Some(&overflow_req) = reqs.last() else {
            return Err(TestCaseError::fail("strategy guarantees at least 3 requests"));
        };
        prop_assert_eq!(
            coord.observe(overflow_req, res, expires_at, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), cap);

        // Once earlier items expire, observing a new valid request prunes them.
        let later = expires_at;
        let later_expiry = later.saturating_add(ttl);
        prop_assert_eq!(
            coord.observe(overflow_req, res, later_expiry, later),
            ShortCircuit::NewWork { reservation: res }
        );
        prop_assert_eq!(coord.len(), 1);
    }
}
