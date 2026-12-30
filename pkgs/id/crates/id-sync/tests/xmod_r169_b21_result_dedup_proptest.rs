//! Property-based tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Covers `ResultSet` deduplication, conflict rejection, order-independent digest,
//! canonical byte layout, `RequestCoordinator` in-flight attachment, reservation
//! preservation, completion idempotency/conflict, cache eviction without rerun,
//! capacity backpressure (`LedgerFull`), expiry pruning, and policy reauthorization.
//!
//! Refs #10210.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_merges_matching_body_and_rejects_conflicting_body(
        rid in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        p1 in any::<PeerKey>(),
        p2 in any::<PeerKey>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..32),
        proof2 in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(p1 != p2);

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());

        prop_assert_eq!(set.register(rid, body_a, p1, proof1.clone()), Registration::New);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);

        prop_assert_eq!(set.register(rid, body_a, p2, proof2), Registration::Merged);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);

        let digest_before = set.digest();
        prop_assert_eq!(set.register(rid, body_b, p1, proof1), Registration::ConflictingBody);
        prop_assert_eq!(set.digest(), digest_before);
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);

        let entry = set
            .get(&rid)
            .ok_or_else(|| TestCaseError::fail("missing entry after registration"))?;
        prop_assert_eq!(entry.body_digest, body_a);
        prop_assert!(entry.has_responder(&p1));
        prop_assert!(entry.has_responder(&p2));
    }

    #[test]
    fn result_set_digest_is_order_independent(
        rid_a in any::<ResultId>(),
        rid_b in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        p1 in any::<PeerKey>(),
        p2 in any::<PeerKey>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..24),
        proof2 in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        prop_assume!(rid_a != rid_b);
        prop_assume!(p1 != p2);

        let mut fwd = ResultSet::new();
        fwd.register(rid_a, body_a, p1, proof1.clone());
        fwd.register(rid_a, body_a, p2, proof2.clone());
        fwd.register(rid_b, body_b, p2, proof2.clone());

        let mut rev = ResultSet::new();
        rev.register(rid_b, body_b, p2, proof2.clone());
        rev.register(rid_a, body_a, p2, proof2);
        rev.register(rid_a, body_a, p1, proof1);

        prop_assert_eq!(&fwd, &rev);
        prop_assert_eq!(fwd.digest(), rev.digest());
    }

    #[test]
    fn canonical_bytes_matches_exact_layout_and_length(
        rid in any::<ResultId>(),
        body in any::<[u8; 32]>(),
        p1 in any::<PeerKey>(),
        p2 in any::<PeerKey>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..24),
        proof2 in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        prop_assume!(p1 != p2);
        let mut set = ResultSet::new();
        set.register(rid, body, p1, proof1.clone());
        set.register(rid, body, p2, proof2.clone());

        let entry = set
            .get(&rid)
            .ok_or_else(|| TestCaseError::fail("missing registered entry"))?;
        let bytes = entry.canonical_bytes();

        let expected_len = 32 + 32 + 4 + (32 + 4 + proof1.len()) + (32 + 4 + proof2.len());
        prop_assert_eq!(bytes.len(), expected_len);
        prop_assert_eq!(&bytes[0..32], &rid);
        prop_assert_eq!(&bytes[32..64], &body);
        prop_assert_eq!(&bytes[64..68], &2_u32.to_be_bytes());
    }

    #[test]
    fn coordinator_attaches_in_flight_duplicates_to_original_reservation(
        req in any::<RequestId>(),
        resv_orig in any::<ReservationId>(),
        resv_dup in any::<ReservationId>(),
        dup_count in 1_u32..8_u32,
        now in 0_u64..10_000_u64,
        ttl in 1_u64..5_000_u64,
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(4);

        let first = coord.observe(req, resv_orig, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv_orig });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        for expected_att in 1..=dup_count {
            let next = coord.observe(req, resv_dup, expires_at.saturating_add(100), now);
            prop_assert_eq!(
                &next,
                &ShortCircuit::Attached {
                    reservation: resv_orig,
                    attachments: expected_att,
                }
            );
            prop_assert!(!next.requires_execution());
            prop_assert!(next.is_short_circuited());
        }
        prop_assert_eq!(coord.len(), 1);
    }

    #[test]
    fn coordinator_complete_checks_reservation_conflict_and_reauthorization(
        req in any::<RequestId>(),
        unknown_req in any::<RequestId>(),
        resv in any::<ReservationId>(),
        wrong_resv in any::<ReservationId>(),
        rid in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        p_ok in any::<PeerKey>(),
        p_revoked in any::<PeerKey>(),
    ) {
        prop_assume!(req != unknown_req);
        prop_assume!(resv != wrong_resv);
        prop_assume!(body_a != body_b);
        prop_assume!(p_ok != p_revoked);

        let mut set_a = ResultSet::new();
        set_a.register(rid, body_a, p_ok, vec![1]);
        set_a.register(rid, body_a, p_revoked, vec![2]);

        let mut set_b = ResultSet::new();
        set_b.register(rid, body_b, p_ok, vec![3]);

        let mut coord = RequestCoordinator::new(4);
        prop_assert_eq!(coord.complete(unknown_req, resv, set_a.clone()), Err(DedupError::UnknownWork));

        let _ = coord.observe(req, resv, 1_000, 10);
        prop_assert_eq!(
            coord.complete(req, wrong_resv, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        // Idempotent repeat with same set succeeds.
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        // Different outcome conflicts.
        prop_assert_eq!(coord.complete(req, resv, set_b), Err(DedupError::OutcomeConflict));

        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        let cached = coord.observe(req, wrong_resv, 1_000, 20);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: set_a.clone() });

        prop_assert!(reauthorize(&set_a, |_| true));
        prop_assert!(!reauthorize(&set_a, |k| *k != p_revoked));
        prop_assert_eq!(
            cached.clone().reauthorized(|_| true),
            ShortCircuit::Cached { results: set_a }
        );
        prop_assert_eq!(
            cached.reauthorized(|k| *k != p_revoked),
            ShortCircuit::ReauthorizationDenied
        );
    }

    #[test]
    fn coordinator_eviction_blocks_rerun_until_expiry(
        req in any::<RequestId>(),
        resv in any::<ReservationId>(),
        resv_other in any::<ReservationId>(),
        now in 0_u64..10_000_u64,
        ttl in 5_u64..1_000_u64,
    ) {
        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(4);
        let _ = coord.observe(req, resv, expires_at, now);
        prop_assert!(!coord.evict_results(&req, now));

        prop_assert_eq!(coord.complete(req, resv, ResultSet::new()), Ok(()));
        prop_assert!(coord.evict_results(&req, now.saturating_add(1)));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert!(!coord.evict_results(&req, now.saturating_add(1)));

        let after_evict = coord.observe(req, resv_other, expires_at, now.saturating_add(2));
        prop_assert_eq!(after_evict, ShortCircuit::ResultEvicted { reservation: resv });
        prop_assert_eq!(
            coord.complete(req, resv, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        let after_expiry = coord.observe(req, resv_other, expires_at, expires_at);
        prop_assert_eq!(after_expiry, ShortCircuit::Expired);
    }

    #[test]
    fn coordinator_enforces_capacity_and_prunes_expired_entries(
        r1 in any::<RequestId>(),
        r2 in any::<RequestId>(),
        r3 in any::<RequestId>(),
        resv in any::<ReservationId>(),
        base in 10_u64..5_000_u64,
    ) {
        prop_assume!(r1 != r2 && r1 != r3 && r2 != r3);
        let mut coord = RequestCoordinator::new(2);
        prop_assert_eq!(coord.capacity(), 2);

        prop_assert_eq!(
            coord.observe(r1, resv, base.saturating_add(10), base),
            ShortCircuit::NewWork { reservation: resv }
        );
        prop_assert_eq!(
            coord.observe(r2, resv, base.saturating_add(20), base),
            ShortCircuit::NewWork { reservation: resv }
        );
        // Full of unexpired items: must refuse with LedgerFull rather than evicting live state.
        prop_assert_eq!(
            coord.observe(r3, resv, base.saturating_add(30), base.saturating_add(5)),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), 2);

        // Once r1 has expired, observing r3 prunes r1 and admits r3.
        prop_assert_eq!(
            coord.observe(r3, resv, base.saturating_add(30), base.saturating_add(10)),
            ShortCircuit::NewWork { reservation: resv }
        );
        prop_assert_eq!(coord.len(), 2);

        // Pruning past all expiries empties the coordinator.
        let removed = coord.prune(base.saturating_add(30));
        prop_assert_eq!(removed, 2);
        prop_assert!(coord.is_empty());
    }
}
