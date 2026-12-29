//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (#10210, S1.67-S1.68).
//!
//! Covers:
//! 1. `ResultSet` insertion-order invariance, canonical byte framing, and SHA-256 digest determinism.
//! 2. `ResultSet::register` conflict rejection (`ConflictingBody`) and first-proof-wins retention.
//! 3. `RequestCoordinator` in-flight attachment, reservation reuse, completion idempotency, and error paths.
//! 4. Result eviction (`ResultEvicted`), origin expiry (`Expired`), capacity enforcement (`LedgerFull`),
//!    automatic pruning, and state-counter conservation.
//! 5. `reauthorize` and `ShortCircuit::reauthorized` policy-gate enforcement across all variants.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_result_set_order_invariance_canonical_bytes_and_digest_determinism(
        items in prop::collection::vec(
            (
                any::<ResultId>(),
                any::<[u8; 32]>(),
                prop::collection::vec(
                    (any::<PeerKey>(), prop::collection::vec(any::<u8>(), 0..24)),
                    1..=4
                ),
            ),
            1..=6
        ),
    ) {
        // Deduplicate by result_id and responder so both orderings observe identical (id, body, responder -> proof).
        let mut unique_triples = Vec::new();
        let mut seen_ids = BTreeSet::new();
        for (rid, body, proofs) in items {
            if !seen_ids.insert(rid) {
                continue;
            }
            let mut seen_peers = BTreeSet::new();
            for (peer, proof) in proofs {
                if seen_peers.insert(peer) {
                    unique_triples.push((rid, body, peer, proof));
                }
            }
        }

        let mut fwd = ResultSet::new();
        for (rid, body, peer, proof) in &unique_triples {
            let reg = fwd.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        let mut rev = ResultSet::new();
        for (rid, body, peer, proof) in unique_triples.iter().rev() {
            let reg = rev.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(&fwd, &rev);
        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.total_provenance_count(), rev.total_provenance_count());
        prop_assert_eq!(fwd.digest(), rev.digest());

        // Verify canonical_bytes framing length for every entry.
        for entry in fwd.entries() {
            let expected_len: usize = 32
                + 32
                + 4
                + entry
                    .provenance
                    .values()
                    .map(|p| 32 + 4 + p.len())
                    .sum::<usize>();
            let raw = entry.canonical_bytes();
            prop_assert_eq!(raw.len(), expected_len);
            prop_assert_eq!(&raw[0..32], &entry.result_id);
            prop_assert_eq!(&raw[32..64], &entry.body_digest);
        }
    }

    #[test]
    fn prop_result_set_register_conflict_and_first_proof_retention(
        rid in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        mut body_b in any::<[u8; 32]>(),
        peer_1 in any::<PeerKey>(),
        mut peer_2 in any::<PeerKey>(),
        proof_1 in prop::collection::vec(any::<u8>(), 1..32),
        proof_1_alt in prop::collection::vec(any::<u8>(), 1..32),
        proof_2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        if body_b == body_a {
            body_b[0] ^= 0xFF;
        }
        if peer_2 == peer_1 {
            peer_2[0] ^= 0x01;
        }

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.register(rid, body_a, peer_1, proof_1.clone()), Registration::New);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);

        // Same responder with a different proof keeps the original proof intact.
        prop_assert_eq!(set.register(rid, body_a, peer_1, proof_1_alt), Registration::Merged);
        let Some(entry) = set.get(&rid) else {
            return Err(TestCaseError::fail("missing registered result entry"));
        };
        prop_assert_eq!(entry.provenance.get(&peer_1), Some(&proof_1));
        prop_assert_eq!(entry.provenance_count(), 1);

        // Second distinct responder attaches its proof.
        prop_assert_eq!(set.register(rid, body_a, peer_2, proof_2.clone()), Registration::Merged);
        prop_assert_eq!(set.total_provenance_count(), 2);

        let digest_before = set.digest();
        // Conflicting body digest is refused and leaves state and digest untouched.
        prop_assert_eq!(
            set.register(rid, body_b, peer_2, vec![0xAA]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.digest(), digest_before);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);
    }

    #[test]
    fn prop_coordinator_in_flight_attachment_completion_idempotency_and_errors(
        req in any::<RequestId>(),
        mut other_req in any::<RequestId>(),
        resv in any::<ReservationId>(),
        mut wrong_resv in any::<ReservationId>(),
        rid_a in any::<ResultId>(),
        rid_b in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer in any::<PeerKey>(),
        now in 0u64..100_000u64,
        ttl in 1u64..10_000u64,
        dup_count in 1u32..=6u32,
    ) {
        if other_req == req {
            other_req[0] ^= 0x01;
        }
        if wrong_resv == resv {
            wrong_resv[0] ^= 0x01;
        }
        let expires_at = now.saturating_add(ttl);

        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(coord.capacity(), 4);
        prop_assert!(coord.is_empty());

        // Completing unknown work fails with UnknownWork.
        prop_assert_eq!(
            coord.complete(other_req, resv, ResultSet::new()),
            Err(DedupError::UnknownWork)
        );

        let first = coord.observe(req, resv, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // In-flight duplicates always attach to the original reservation.
        for expected_att in 1..=dup_count {
            let dup = coord.observe(req, wrong_resv, expires_at, now);
            prop_assert_eq!(
                &dup,
                &ShortCircuit::Attached {
                    reservation: resv,
                    attachments: expected_att,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        // Wrong reservation cannot complete the work item.
        let mut set_a = ResultSet::new();
        set_a.register(rid_a, body_a, peer, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(req, wrong_resv, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Valid completion transitions to Completed and is idempotent.
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        // Conflicting completion under the same reservation fails with OutcomeConflict.
        let mut set_b = ResultSet::new();
        set_b.register(rid_b, body_b, peer, vec![4, 5, 6]);
        if set_b != set_a {
            prop_assert_eq!(
                coord.complete(req, resv, set_b),
                Err(DedupError::OutcomeConflict)
            );
        }

        // Live duplicate after completion receives Cached.
        let cached = coord.observe(req, wrong_resv, expires_at, now);
        prop_assert_eq!(&cached, &ShortCircuit::Cached { results: set_a });
        prop_assert!(cached.is_short_circuited());
    }

    #[test]
    fn prop_coordinator_eviction_expiry_and_capacity_pruning_invariants(
        req1 in any::<RequestId>(),
        mut req2 in any::<RequestId>(),
        mut req3 in any::<RequestId>(),
        resv1 in any::<ReservationId>(),
        resv2 in any::<ReservationId>(),
        resv3 in any::<ReservationId>(),
        now in 10u64..100_000u64,
        ttl1 in 1u64..500u64,
        ttl2 in 501u64..2_000u64,
    ) {
        if req2 == req1 {
            req2[0] ^= 0x01;
        }
        while req3 == req1 || req3 == req2 {
            req3[0] = req3[0].wrapping_add(1);
        }

        let exp1 = now.saturating_add(ttl1);
        let exp2 = now.saturating_add(ttl2);

        let mut coord = RequestCoordinator::new(2);

        // Already-expired untracked request returns Expired without entering ledger.
        prop_assert_eq!(coord.observe(req3, resv3, now, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        // Admit two live items filling capacity=2.
        prop_assert_eq!(
            coord.observe(req1, resv1, exp1, now),
            ShortCircuit::NewWork { reservation: resv1 }
        );
        // Evicting an InFlight item returns false.
        prop_assert!(!coord.evict_results(&req1, now));

        prop_assert_eq!(coord.complete(req1, resv1, ResultSet::new()), Ok(()));
        prop_assert!(coord.evict_results(&req1, now));
        prop_assert!(!coord.evict_results(&req1, now));
        prop_assert_eq!(coord.evicted_count(), 1);

        // Observing an evicted live item reports ResultEvicted with the original reservation.
        prop_assert_eq!(
            coord.observe(req1, resv3, exp1, now),
            ShortCircuit::ResultEvicted { reservation: resv1 }
        );
        // Completing an evicted item fails with OutcomeConflict.
        prop_assert_eq!(
            coord.complete(req1, resv1, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        prop_assert_eq!(
            coord.observe(req2, resv2, exp2, now),
            ShortCircuit::NewWork { reservation: resv2 }
        );
        prop_assert_eq!(
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count(),
            coord.len()
        );

        // Coordinator is full of live items -> req3 gets LedgerFull.
        prop_assert_eq!(
            coord.observe(req3, resv3, exp2, now),
            ShortCircuit::LedgerFull
        );

        // At exp1, req1 is expired while req2 is still live.
        prop_assert_eq!(coord.observe(req1, resv1, exp1, exp1), ShortCircuit::Expired);
        // Submitting req3 at exp1 triggers automatic pruning of req1 and admits req3.
        prop_assert_eq!(
            coord.observe(req3, resv3, exp2, exp1),
            ShortCircuit::NewWork { reservation: resv3 }
        );
        prop_assert_eq!(coord.len(), 2);
        prop_assert_eq!(coord.evicted_count(), 0);
        prop_assert_eq!(coord.in_flight_count(), 2);

        // Pruning at exp2 clears all remaining items.
        prop_assert_eq!(coord.prune(exp2), 2);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn prop_reauthorize_and_short_circuit_reauthorized_policy_gate(
        rid in any::<ResultId>(),
        body in any::<[u8; 32]>(),
        peer_ok in any::<PeerKey>(),
        mut peer_revoked in any::<PeerKey>(),
        resv in any::<ReservationId>(),
    ) {
        if peer_revoked == peer_ok {
            peer_revoked[0] ^= 0xFF;
        }

        // Empty set is vacuously authorized.
        let empty = ResultSet::new();
        prop_assert!(reauthorize(&empty, |_| false));

        let mut set = ResultSet::new();
        set.register(rid, body, peer_ok, vec![1]);
        prop_assert!(reauthorize(&set, |k| *k == peer_ok));
        prop_assert_eq!(
            ShortCircuit::Cached { results: set.clone() }.reauthorized(|k| *k == peer_ok),
            ShortCircuit::Cached { results: set.clone() }
        );

        // Adding a disallowed responder denies release of the entire cached set.
        set.register(rid, body, peer_revoked, vec![2]);
        prop_assert!(!reauthorize(&set, |k| *k == peer_ok));
        prop_assert_eq!(
            ShortCircuit::Cached { results: set }.reauthorized(|k| *k == peer_ok),
            ShortCircuit::ReauthorizationDenied
        );

        // Non-Cached variants pass through reauthorized() unchanged even under deny-all policy.
        for passthrough in [
            ShortCircuit::NewWork { reservation: resv },
            ShortCircuit::Attached {
                reservation: resv,
                attachments: 2,
            },
            ShortCircuit::ResultEvicted { reservation: resv },
            ShortCircuit::Expired,
            ShortCircuit::ReauthorizationDenied,
            ShortCircuit::LedgerFull,
        ] {
            prop_assert_eq!(passthrough.clone().reauthorized(|_| false), passthrough);
        }
    }
}
