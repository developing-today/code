//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (Refs #10210).
//!
//! Covers `ResultSet` provenance merging, contradiction refusal, canonical-order digest stability,
//! `RequestCoordinator` in-flight/completed/evicted/expired lifecycle, reauthorization gating,
//! and fail-closed capacity bounds.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn proof_strategy() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..32)
}

proptest! {
    #[test]
    fn result_set_dedup_merges_provenance_refuses_conflicts_and_is_order_independent(
        result_id in bytes32_strategy(),
        body_a in bytes32_strategy(),
        body_b in bytes32_strategy(),
        peer_a in bytes32_strategy(),
        peer_b in bytes32_strategy(),
        peer_c in bytes32_strategy(),
        proof_a in proof_strategy(),
        proof_b in proof_strategy(),
        proof_c in proof_strategy(),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_a != peer_b);

        let mut forward = ResultSet::new();
        prop_assert!(forward.is_empty());
        prop_assert_eq!(forward.len(), 0);
        prop_assert_eq!(forward.total_provenance_count(), 0);

        prop_assert_eq!(
            forward.register(result_id, body_a, peer_a, proof_a.clone()),
            Registration::New
        );
        prop_assert_eq!(
            forward.register(result_id, body_a, peer_b, proof_b.clone()),
            Registration::Merged
        );
        prop_assert_eq!(forward.len(), 1);
        prop_assert_eq!(forward.total_provenance_count(), 2);

        let digest_before_conflict = forward.digest();
        prop_assert_eq!(
            forward.register(result_id, body_b, peer_c, proof_c),
            Registration::ConflictingBody
        );
        prop_assert_eq!(forward.digest(), digest_before_conflict);
        prop_assert_eq!(forward.total_provenance_count(), 2);

        let mut reverse = ResultSet::new();
        prop_assert_eq!(
            reverse.register(result_id, body_a, peer_b, proof_b),
            Registration::New
        );
        prop_assert_eq!(
            reverse.register(result_id, body_a, peer_a, proof_a),
            Registration::Merged
        );

        prop_assert_eq!(forward.digest(), reverse.digest());
        if let (Some(e_fwd), Some(e_rev)) = (forward.get(&result_id), reverse.get(&result_id)) {
            prop_assert_eq!(e_fwd.canonical_bytes(), e_rev.canonical_bytes());
            prop_assert_eq!(e_fwd.provenance_count(), 2);
            prop_assert!(e_fwd.has_responder(&peer_a));
            prop_assert!(e_fwd.has_responder(&peer_b));
        } else {
            return Err(TestCaseError::fail("registered result_id missing from ResultSet"));
        }
    }

    #[test]
    fn coordinator_lifecycle_reauthorization_eviction_and_expiry(
        req in bytes32_strategy(),
        res_primary in bytes32_strategy(),
        res_other in bytes32_strategy(),
        result_id in bytes32_strategy(),
        body_a in bytes32_strategy(),
        body_b in bytes32_strategy(),
        peer_ok in bytes32_strategy(),
        peer_revoked in bytes32_strategy(),
        proof in proof_strategy(),
        now in 1_000u64..100_000u64,
        ttl in 1u64..10_000u64,
    ) {
        prop_assume!(res_primary != res_other);
        prop_assume!(body_a != body_b);
        prop_assume!(peer_ok != peer_revoked);

        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        let first = coord.observe(req, res_primary, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: res_primary });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        let attached = coord.observe(req, res_other, expires_at, now);
        prop_assert_eq!(
            &attached,
            &ShortCircuit::Attached {
                reservation: res_primary,
                attachments: 1,
            }
        );
        prop_assert!(!attached.requires_execution());
        prop_assert!(attached.is_short_circuited());

        let mut results = ResultSet::new();
        results.register(result_id, body_a, peer_ok, proof.clone());
        results.register(result_id, body_a, peer_revoked, proof.clone());

        let mut conflicting_results = ResultSet::new();
        conflicting_results.register(result_id, body_b, peer_ok, proof);

        prop_assert_eq!(
            coord.complete(req, res_other, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, res_primary, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, res_primary, results.clone()), Ok(()));
        prop_assert_eq!(
            coord.complete(req, res_primary, conflicting_results),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        let cached = coord.observe(req, res_other, expires_at, now);
        prop_assert_eq!(&cached, &ShortCircuit::Cached { results: results.clone() });
        prop_assert!(cached.is_short_circuited());
        prop_assert!(reauthorize(&results, |_| true));
        prop_assert!(!reauthorize(&results, |p| p != &peer_revoked));
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results: results.clone() }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| p != &peer_revoked),
            ShortCircuit::ReauthorizationDenied
        );

        prop_assert!(coord.evict_results(&req, now));
        prop_assert!(!coord.evict_results(&req, now));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);

        let evicted = coord.observe(req, res_other, expires_at, now);
        prop_assert_eq!(
            evicted,
            ShortCircuit::ResultEvicted {
                reservation: res_primary,
            }
        );
        prop_assert_eq!(
            coord.complete(req, res_primary, results),
            Err(DedupError::OutcomeConflict)
        );

        prop_assert_eq!(
            coord.observe(req, res_other, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn coordinator_capacity_fails_closed_until_expired_pruned(
        req_a in bytes32_strategy(),
        req_b in bytes32_strategy(),
        res_a in bytes32_strategy(),
        res_b in bytes32_strategy(),
        now in 1_000u64..100_000u64,
        ttl in 1u64..5_000u64,
    ) {
        prop_assume!(req_a != req_b);

        let expires_a = now + ttl;
        let mut coord = RequestCoordinator::new(1);
        prop_assert_eq!(
            coord.observe(req_a, res_a, expires_a, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(
            coord.observe(req_b, res_b, expires_a + 10, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), 1);

        let after_expiry = expires_a;
        prop_assert_eq!(
            coord.observe(req_b, res_b, after_expiry + 10, after_expiry),
            ShortCircuit::NewWork { reservation: res_b }
        );
        prop_assert_eq!(coord.len(), 1);
    }
}
