#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (Run 111).
//!
//! Covers `ResultSet` insertion-order independence, canonical byte length and digest
//! stability, provenance merging vs. `ConflictingBody` refusal, `RequestCoordinator`
//! in-flight attachment, reservation preservation, completion idempotency/conflict,
//! cache eviction without rerun, `reauthorize` / `ShortCircuit::reauthorized` gating,
//! capacity backpressure (`LedgerFull`), expiry precedence, and `prune` reclamation.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn result_set_is_order_independent_and_rejects_conflicting_body(
        items in prop::collection::vec((0u8..8, arb_bytes32(), prop::collection::vec(any::<u8>(), 0..32)), 1..16),
        conflict_flip in 1u8..=u8::MAX,
    ) {
        // Assign one canonical body_digest per result_id tag so valid registrations agree,
        // while each registration uses a distinct responder key (indexed by position).
        let mut canonical_bodies = [[0u8; 32]; 8];
        for (i, slot) in canonical_bodies.iter_mut().enumerate() {
            let tag = u8::try_from(i).unwrap_or(0);
            *slot = [tag.wrapping_mul(17).wrapping_add(3); 32];
        }

        let mut records = Vec::with_capacity(items.len());
        for (idx, (rid_tag, mut responder, proof)) in items.into_iter().enumerate() {
            responder[0] = u8::try_from(idx).unwrap_or(0);
            let result_id = [rid_tag; 32];
            let body_digest = canonical_bodies[usize::from(rid_tag)];
            records.push((result_id, body_digest, responder, proof));
        }

        let mut fwd = ResultSet::new();
        for (rid, body, resp, proof) in &records {
            let verdict = fwd.register(*rid, *body, *resp, proof.clone());
            prop_assert!(matches!(verdict, Registration::New | Registration::Merged));
        }

        let mut rev = ResultSet::new();
        for (rid, body, resp, proof) in records.iter().rev() {
            let verdict = rev.register(*rid, *body, *resp, proof.clone());
            prop_assert!(matches!(verdict, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.total_provenance_count(), rev.total_provenance_count());
        prop_assert_eq!(fwd.digest(), rev.digest());
        prop_assert_eq!(&fwd, &rev);

        // Verify canonical byte length formula on every entry.
        for entry in fwd.entries() {
            let expected_len: usize = 32
                + 32
                + 4
                + entry
                    .provenance
                    .values()
                    .map(|p| 32 + 4 + p.len())
                    .sum::<usize>();
            prop_assert_eq!(entry.canonical_bytes().len(), expected_len);
        }

        // Offering a conflicting body digest for an existing result_id fails without mutating state.
        let (first_rid, first_body, _, _) = records[0];
        let mut conflicting = first_body;
        conflicting[0] ^= conflict_flip;
        let digest_before = fwd.digest();
        let prov_before = fwd.total_provenance_count();
        let verdict = fwd.register(first_rid, conflicting, [0xffu8; 32], vec![9, 9]);
        prop_assert_eq!(verdict, Registration::ConflictingBody);
        prop_assert_eq!(fwd.digest(), digest_before);
        prop_assert_eq!(fwd.total_provenance_count(), prov_before);
    }

    #[test]
    fn coordinator_lifecycle_preserves_reservation_reauthorizes_and_never_reruns_evicted(
        req in arb_bytes32(),
        resv1 in arb_bytes32(),
        mut resv2 in arb_bytes32(),
        rid in arb_bytes32(),
        body in arb_bytes32(),
        resp_a in arb_bytes32(),
        mut resp_b in arb_bytes32(),
        now in 0u64..100_000,
        ttl in 10u64..1_000,
        extra_attachments in 1u32..8,
    ) {
        if resv2 == resv1 {
            resv2[0] ^= 1;
        }
        if resp_b == resp_a {
            resp_b[0] ^= 1;
        }
        let expires_at = now + ttl;

        let mut results = ResultSet::new();
        prop_assert_eq!(results.register(rid, body, resp_a, vec![1, 2, 3]), Registration::New);
        prop_assert_eq!(results.register(rid, body, resp_b, vec![4, 5]), Registration::Merged);

        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        // Unknown work cannot complete.
        prop_assert_eq!(coord.complete(req, resv1, results.clone()), Err(DedupError::UnknownWork));

        // First observation creates NewWork.
        let first = coord.observe(req, resv1, expires_at, now);
        prop_assert_eq!(first.clone(), ShortCircuit::NewWork { reservation: resv1 });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // In-flight duplicates attach to original reservation regardless of caller's proposed reservation.
        for step in 1..=extra_attachments {
            let attached = coord.observe(req, resv2, expires_at, now);
            prop_assert_eq!(
                attached.clone(),
                ShortCircuit::Attached {
                    reservation: resv1,
                    attachments: step,
                }
            );
            prop_assert!(!attached.requires_execution());
            prop_assert!(attached.is_short_circuited());
        }

        // Wrong reservation cannot complete.
        prop_assert_eq!(
            coord.complete(req, resv2, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Correct reservation completes; repeated identical completion is idempotent.
        prop_assert_eq!(coord.complete(req, resv1, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv1, results.clone()), Ok(()));
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        // Completing with a different ResultSet fails with OutcomeConflict.
        let different = ResultSet::new();
        prop_assert_eq!(coord.complete(req, resv1, different), Err(DedupError::OutcomeConflict));

        // Cached observation returns results; reauthorization blocks if any responder is disallowed.
        let cached = coord.observe(req, resv2, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: results.clone() });
        prop_assert!(reauthorize(&results, |_| true));
        prop_assert!(!reauthorize(&results, |k| *k != resp_b));
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results: results.clone() }
        );
        prop_assert_eq!(
            cached.reauthorized(|k| *k != resp_a),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results before expiry keeps the ledger entry so duplicates get ResultEvicted, never NewWork.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert!(!coord.evict_results(&req, now));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, resv2, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv1 }
        );
        prop_assert_eq!(coord.complete(req, resv1, results), Err(DedupError::OutcomeConflict));

        // Conservation invariant before expiry.
        prop_assert_eq!(
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count(),
            coord.len()
        );

        // At/after expiry, observe returns Expired and prune removes the item.
        prop_assert_eq!(coord.observe(req, resv2, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn coordinator_enforces_capacity_and_reclaims_expired_slots_on_observe(
        cap in 1usize..6,
        now in 10u64..10_000,
        ttl in 1u64..500,
    ) {
        let mut coord = RequestCoordinator::new(cap);
        let expires_at = now + ttl;

        // Already-expired request is rejected without consuming capacity.
        prop_assert_eq!(coord.observe([0xffu8; 32], [1u8; 32], now, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        for i in 0..cap {
            let tag = u8::try_from(i).unwrap_or(0);
            let req = [tag; 32];
            let resv = [tag.wrapping_add(100); 32];
            prop_assert_eq!(
                coord.observe(req, resv, expires_at, now),
                ShortCircuit::NewWork { reservation: resv }
            );
        }
        prop_assert_eq!(coord.len(), cap);

        // Additional live request while full fails closed with LedgerFull.
        let extra_req = [0xeeu8; 32];
        let extra_resv = [0xddu8; 32];
        prop_assert_eq!(
            coord.observe(extra_req, extra_resv, expires_at + 10, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), cap);

        // Once original items expire, observing extra_req prunes them and admits NewWork.
        prop_assert_eq!(
            coord.observe(extra_req, extra_resv, expires_at + 10, expires_at),
            ShortCircuit::NewWork {
                reservation: extra_resv
            }
        );
        prop_assert_eq!(coord.len(), 1);
    }
}
