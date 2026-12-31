//! Property-based tests for `id_sync::federation::slices::b21_result_dedup`
//! (Refs #10210, Refs #10160, Refs #9106).
//!
//! Verifies `ResultSet` provenance merging, contradiction refusal, and
//! insertion-order-independent digesting, plus `RequestCoordinator` in-flight
//! attachment, reservation binding, idempotent completion, policy
//! reauthorization, eviction/expiry non-rerun guarantees, and capacity pruning.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit,
};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(40))]

    #[test]
    fn result_set_merges_provenance_rejects_contradiction_and_is_order_independent(
        id_a in proptest::array::uniform32(any::<u8>()),
        id_b in proptest::array::uniform32(any::<u8>()),
        body_a in proptest::array::uniform32(any::<u8>()),
        body_b in proptest::array::uniform32(any::<u8>()),
        alt_body in proptest::array::uniform32(any::<u8>()),
        peer1 in proptest::array::uniform32(any::<u8>()),
        peer2 in proptest::array::uniform32(any::<u8>()),
        proof1 in proptest::collection::vec(any::<u8>(), 1..32),
        proof2 in proptest::collection::vec(any::<u8>(), 1..32),
    ) {
        prop_assume!(id_a != id_b);
        prop_assume!(peer1 != peer2);
        prop_assume!(body_a != alt_body);

        let mut set1 = ResultSet::new();
        prop_assert!(set1.is_empty());
        prop_assert_eq!(set1.register(id_a, body_a, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set1.register(id_a, body_a, peer2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(set1.len(), 1);
        prop_assert_eq!(set1.total_provenance_count(), 2);

        let entry = set1
            .get(&id_a)
            .ok_or_else(|| TestCaseError::fail("expected entry for id_a"))?;
        prop_assert!(entry.has_responder(&peer1));
        prop_assert!(entry.has_responder(&peer2));
        prop_assert_eq!(entry.provenance_count(), 2);

        // Contradictory body digest under the same result ID is refused cleanly.
        prop_assert_eq!(
            set1.register(id_a, alt_body, peer1, vec![0xff]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set1.total_provenance_count(), 2);

        // Insertion-order independence for ResultSet::digest().
        prop_assert_eq!(set1.register(id_b, body_b, peer1, proof1.clone()), Registration::New);

        let mut set2 = ResultSet::new();
        prop_assert_eq!(set2.register(id_b, body_b, peer1, proof1.clone()), Registration::New);
        prop_assert_eq!(set2.register(id_a, body_a, peer2, proof2), Registration::New);
        prop_assert_eq!(set2.register(id_a, body_a, peer1, proof1), Registration::Merged);

        prop_assert_eq!(set1.digest(), set2.digest());
        prop_assert_eq!(set1, set2);
    }

    #[test]
    fn coordinator_attaches_caches_reauthorizes_and_never_reruns_evicted_or_expired(
        req_id in proptest::array::uniform32(any::<u8>()),
        res_orig in proptest::array::uniform32(any::<u8>()),
        res_dup in proptest::array::uniform32(any::<u8>()),
        result_id in proptest::array::uniform32(any::<u8>()),
        body_digest in proptest::array::uniform32(any::<u8>()),
        alt_digest in proptest::array::uniform32(any::<u8>()),
        peer in proptest::array::uniform32(any::<u8>()),
        now in 100u64..10_000,
        ttl in 10u64..1_000,
    ) {
        prop_assume!(res_orig != res_dup);
        prop_assume!(body_digest != alt_digest);
        let expires_at = now + ttl;

        let mut coord = RequestCoordinator::new(8);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 8);

        // 1. First sight -> NewWork.
        let first = coord.observe(req_id, res_orig, expires_at, now);
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(first, ShortCircuit::NewWork { reservation: res_orig });
        prop_assert_eq!(coord.in_flight_count(), 1);

        // 2. In-flight duplicate -> Attached to original reservation.
        let dup = coord.observe(req_id, res_dup, expires_at, now + 1);
        prop_assert!(dup.is_short_circuited());
        prop_assert_eq!(
            dup,
            ShortCircuit::Attached {
                reservation: res_orig,
                attachments: 1,
            }
        );

        // 3. Complete requires matching reservation and is idempotent.
        let mut results = ResultSet::new();
        prop_assert_eq!(
            results.register(result_id, body_digest, peer, vec![1, 2, 3]),
            Registration::New
        );
        prop_assert_eq!(
            coord.complete(req_id, res_dup, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req_id, res_orig, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_orig, results.clone()), Ok(()));
        prop_assert_eq!(coord.completed_count(), 1);

        let mut divergent = ResultSet::new();
        prop_assert_eq!(
            divergent.register(result_id, alt_digest, peer, vec![4, 5, 6]),
            Registration::New
        );
        prop_assert_eq!(
            coord.complete(req_id, res_orig, divergent),
            Err(DedupError::OutcomeConflict)
        );

        // 4. Cached duplicate honors reauthorization policy.
        let cached = coord.observe(req_id, res_dup, expires_at, now + 2);
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == peer),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(cached.reauthorized(|_| false), ShortCircuit::ReauthorizationDenied);

        // 5. Eviction never causes a rerun.
        prop_assert!(coord.evict_results(&req_id, now + 3));
        prop_assert_eq!(coord.evicted_count(), 1);
        let after_evict = coord.observe(req_id, res_dup, expires_at, now + 4);
        prop_assert!(!after_evict.requires_execution());
        prop_assert_eq!(after_evict, ShortCircuit::ResultEvicted { reservation: res_orig });

        // 6. Expiry returns Expired and never reruns.
        let expired = coord.observe(req_id, res_dup, expires_at, expires_at);
        prop_assert_eq!(expired, ShortCircuit::Expired);
    }

    #[test]
    fn coordinator_enforces_capacity_and_prunes_expired_entries(
        cap in 1usize..=4,
        now in 100u64..5_000,
        ttl in 10u64..500,
    ) {
        let mut coord = RequestCoordinator::new(cap);
        for i in (0u8..).take(cap) {
            let req = [i; 32];
            let res = [i.wrapping_add(100); 32];
            prop_assert_eq!(
                coord.observe(req, res, now + ttl, now),
                ShortCircuit::NewWork { reservation: res }
            );
        }
        prop_assert_eq!(coord.len(), cap);

        // Unexpired coordinator at capacity refuses untracked work.
        let overflow_req = [0xee; 32];
        let overflow_res = [0xff; 32];
        prop_assert_eq!(
            coord.observe(overflow_req, overflow_res, now + ttl, now + 1),
            ShortCircuit::LedgerFull
        );

        // After expiry, prune frees all expired slots and admits new work.
        let pruned = coord.prune(now + ttl);
        prop_assert_eq!(pruned, cap);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(
            coord.observe(overflow_req, overflow_res, now + ttl + 50, now + ttl),
            ShortCircuit::NewWork { reservation: overflow_res }
        );
    }
}
