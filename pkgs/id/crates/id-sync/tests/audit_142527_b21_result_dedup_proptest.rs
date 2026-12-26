//! Property-based tests for `federation::slices::b21_result_dedup` (#10210).
//!
//! Covers order-independent coherent result-set deduplication, provenance
//! preservation and body-conflict rejection, request coordinator short-circuit
//! lifecycle (new, attach, complete, cached, evicted, expired, ledger-full),
//! and per-responder reauthorization gating.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_proof() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 0..=32)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn result_set_dedup_is_order_independent_and_rejects_body_conflicts(
        r1 in arb_bytes32(),
        r2 in arb_bytes32(),
        body1 in arb_bytes32(),
        body2 in arb_bytes32(),
        bad_body in arb_bytes32(),
        p1 in arb_bytes32(),
        p2 in arb_bytes32(),
        proof1 in arb_proof(),
        proof2 in arb_proof(),
        proof3 in arb_proof(),
    ) {
        prop_assume!(r1 != r2);
        prop_assume!(p1 != p2);
        prop_assume!(body1 != bad_body);

        let mut fwd = ResultSet::new();
        prop_assert!(fwd.is_empty());
        prop_assert_eq!(fwd.register(r1, body1, p1, proof1.clone()), Registration::New);
        prop_assert_eq!(fwd.register(r1, body1, p2, proof2.clone()), Registration::Merged);
        prop_assert_eq!(fwd.register(r2, body2, p1, proof3.clone()), Registration::New);

        let mut rev = ResultSet::new();
        prop_assert_eq!(rev.register(r2, body2, p1, proof3), Registration::New);
        prop_assert_eq!(rev.register(r1, body1, p2, proof2), Registration::Merged);
        prop_assert_eq!(rev.register(r1, body1, p1, proof1), Registration::Merged);

        prop_assert_eq!(fwd.len(), 2);
        prop_assert_eq!(fwd.total_provenance_count(), 3);
        prop_assert_eq!(fwd.digest(), rev.digest());
        prop_assert_eq!(&fwd, &rev);

        let ordered_ids: Vec<[u8; 32]> = fwd.entries().map(|e| e.result_id).collect();
        prop_assert_eq!(ordered_ids, vec![r1.min(r2), r1.max(r2)]);

        let before_digest = fwd.digest();
        prop_assert_eq!(
            fwd.register(r1, bad_body, p2, vec![9, 9]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(fwd.digest(), before_digest);
        let entry1 = fwd.get(&r1).expect("entry1 must remain present");
        prop_assert_eq!(entry1.body_digest, body1);
        prop_assert_eq!(entry1.provenance_count(), 2);
        prop_assert!(entry1.has_responder(&p1));
        prop_assert!(entry1.has_responder(&p2));
    }

    #[test]
    fn result_set_retains_first_proof_when_same_responder_reoffers(
        rid in arb_bytes32(),
        body in arb_bytes32(),
        responder in arb_bytes32(),
        first_proof in arb_proof(),
        second_proof in arb_proof(),
    ) {
        let mut set = ResultSet::new();
        prop_assert_eq!(
            set.register(rid, body, responder, first_proof.clone()),
            Registration::New
        );
        prop_assert_eq!(
            set.register(rid, body, responder, second_proof),
            Registration::Merged
        );
        let entry = set.get(&rid).expect("entry must exist");
        prop_assert_eq!(entry.provenance_count(), 1);
        prop_assert_eq!(entry.provenance.get(&responder), Some(&first_proof));
    }

    #[test]
    fn coordinator_lifecycle_attach_complete_cache_and_eviction(
        req in arb_bytes32(),
        resv_orig in arb_bytes32(),
        resv_alt in arb_bytes32(),
        extra_attachments in 1u32..=6,
        rid_a in arb_bytes32(),
        rid_b in arb_bytes32(),
        body in arb_bytes32(),
        peer in arb_bytes32(),
    ) {
        prop_assume!(resv_orig != resv_alt);
        prop_assume!(rid_a != rid_b);

        let mut set_a = ResultSet::new();
        set_a.register(rid_a, body, peer, vec![1]);
        let mut set_b = ResultSet::new();
        set_b.register(rid_b, body, peer, vec![2]);

        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(
            coord.complete(req, resv_orig, set_a.clone()),
            Err(DedupError::UnknownWork)
        );

        let first = coord.observe(req, resv_orig, 1_000, 100);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv_orig });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        for expected in 1..=extra_attachments {
            let dup = coord.observe(req, resv_alt, 1_000, 100);
            prop_assert_eq!(
                &dup,
                &ShortCircuit::Attached {
                    reservation: resv_orig,
                    attachments: expected,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        prop_assert_eq!(
            coord.complete(req, resv_alt, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, resv_orig, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv_orig, set_a.clone()), Ok(()));
        prop_assert_eq!(
            coord.complete(req, resv_orig, set_b.clone()),
            Err(DedupError::OutcomeConflict)
        );

        let cached = coord.observe(req, resv_alt, 1_000, 200);
        prop_assert_eq!(&cached, &ShortCircuit::Cached { results: set_a.clone() });
        prop_assert!(cached.is_short_circuited());
        prop_assert_eq!(coord.completed_count(), 1);

        prop_assert!(coord.evict_results(&req, 300));
        prop_assert!(!coord.evict_results(&req, 300));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, resv_alt, 1_000, 400),
            ShortCircuit::ResultEvicted { reservation: resv_orig }
        );
        prop_assert_eq!(
            coord.complete(req, resv_orig, set_a),
            Err(DedupError::OutcomeConflict)
        );
    }

    #[test]
    fn coordinator_capacity_and_prune_preserve_live_items_and_counts(
        capacity in 0usize..=6,
        total_reqs in 1usize..=10,
        prune_now in 0u64..=1_200,
    ) {
        let mut coord = RequestCoordinator::new(capacity);
        prop_assert_eq!(coord.capacity(), capacity);

        for i in 0..total_reqs {
            let mut req = [0u8; 32];
            req[0] = i as u8;
            let resv = [i as u8; 32];
            let expires_at = 200 + (i as u64) * 100;
            let verdict = coord.observe(req, resv, expires_at, 50);
            if i < capacity {
                prop_assert_eq!(verdict, ShortCircuit::NewWork { reservation: resv });
            } else {
                prop_assert_eq!(verdict, ShortCircuit::LedgerFull);
            }
        }

        let before = coord.len();
        let removed = coord.prune(prune_now);
        prop_assert_eq!(before - coord.len(), removed);
        prop_assert_eq!(
            coord.len(),
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count()
        );
    }

    #[test]
    fn coordinator_expiry_boundary_blocks_rerun_and_eviction(
        req in arb_bytes32(),
        resv in arb_bytes32(),
        expires_at in 100u64..=10_000,
        offset in 0u64..=500,
    ) {
        let now = expires_at.saturating_add(offset);
        let mut coord = RequestCoordinator::new(4);

        prop_assert_eq!(coord.observe(req, resv, expires_at, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        prop_assert_eq!(
            coord.observe(req, resv, expires_at, expires_at - 1),
            ShortCircuit::NewWork { reservation: resv }
        );
        prop_assert_eq!(coord.complete(req, resv, ResultSet::new()), Ok(()));
        prop_assert!(!coord.evict_results(&req, now));
        prop_assert_eq!(coord.observe(req, resv, expires_at, now), ShortCircuit::Expired);
    }

    #[test]
    fn reauthorize_enforces_policy_across_all_responders(
        r1 in arb_bytes32(),
        r2 in arb_bytes32(),
        body in arb_bytes32(),
        p_ok in arb_bytes32(),
        p_revoked in arb_bytes32(),
    ) {
        prop_assume!(r1 != r2);
        prop_assume!(p_ok != p_revoked);

        let mut set = ResultSet::new();
        set.register(r1, body, p_ok, vec![1]);
        set.register(r2, body, p_revoked, vec![2]);

        prop_assert!(reauthorize(&set, |_| true));
        prop_assert!(!reauthorize(&set, |p| *p != p_revoked));

        let cached = ShortCircuit::Cached { results: set.clone() };
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results: set }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != p_revoked),
            ShortCircuit::ReauthorizationDenied
        );
        prop_assert_eq!(
            ShortCircuit::Expired.reauthorized(|_| false),
            ShortCircuit::Expired
        );
    }
}
