//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (#10210).
//!
//! Covers `ResultSet` order-invariant canonical digests, responder provenance
//! merging and body-digest conflict rejection, `RequestCoordinator` attach /
//! complete / cache / evict / expire / saturation / prune state transitions,
//! and per-responder policy reauthorization gating.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_digest_is_order_invariant(
        items in prop::collection::vec(
            (any::<ResultId>(), any::<[u8; 32]>(), any::<PeerKey>(), prop::collection::vec(any::<u8>(), 0..=16)),
            1..=12
        )
    ) {
        // Ensure unique result_ids so registration order is a pure permutation without first-body-wins bias.
        let mut unique = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for item in items {
            if seen.insert(item.0) {
                unique.push(item);
            }
        }

        let mut forward = ResultSet::new();
        for (rid, body, peer, proof) in &unique {
            prop_assert_eq!(
                forward.register(*rid, *body, *peer, proof.clone()),
                Registration::New
            );
        }

        let mut reversed = ResultSet::new();
        for (rid, body, peer, proof) in unique.iter().rev() {
            prop_assert_eq!(
                reversed.register(*rid, *body, *peer, proof.clone()),
                Registration::New
            );
        }

        prop_assert_eq!(forward.len(), unique.len());
        prop_assert_eq!(forward.len(), reversed.len());
        prop_assert_eq!(forward.total_provenance_count(), unique.len());
        prop_assert_eq!(forward.digest(), reversed.digest());
        prop_assert_eq!(forward, reversed);
    }

    #[test]
    fn result_set_merges_provenance_and_rejects_conflicting_body(
        result_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<PeerKey>(),
        peer_b in any::<PeerKey>(),
        proof_a in prop::collection::vec(any::<u8>(), 1..=16),
        proof_b in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_a != peer_b);

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(
            set.register(result_id, body_a, peer_a, proof_a.clone()),
            Registration::New
        );
        prop_assert_eq!(
            set.register(result_id, body_a, peer_b, proof_b.clone()),
            Registration::Merged
        );

        let before_digest = set.digest();
        let entry = set.get(&result_id);
        prop_assert!(entry.is_some());
        if let Some(e) = entry {
            prop_assert_eq!(e.provenance_count(), 2);
            prop_assert!(e.has_responder(&peer_a));
            prop_assert!(e.has_responder(&peer_b));
            prop_assert!(!e.canonical_bytes().is_empty());
        }

        // Conflicting body digest under same result_id is refused without mutating state.
        prop_assert_eq!(
            set.register(result_id, body_b, peer_b, proof_b),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.digest(), before_digest);
        prop_assert_eq!(set.total_provenance_count(), 2);
        if let Some(e) = set.get(&result_id) {
            prop_assert_eq!(e.body_digest, body_a);
            prop_assert_eq!(e.provenance.get(&peer_a), Some(&proof_a));
        }
    }

    #[test]
    fn coordinator_attach_complete_cache_and_evict_lifecycle(
        req in any::<RequestId>(),
        resv_orig in any::<ReservationId>(),
        resv_dup in any::<ReservationId>(),
        result_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer in any::<PeerKey>(),
        now in 0u64..=10_000,
        ttl in 2u64..=5_000,
        attach_count in 1u32..=5,
    ) {
        prop_assume!(resv_orig != resv_dup);
        prop_assume!(body_a != body_b);

        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        // First observation starts work.
        let first = coord.observe(req, resv_orig, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv_orig });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // Repeated observations while in flight attach to original reservation.
        for expected_att in 1..=attach_count {
            let att = coord.observe(req, resv_dup, expires_at, now);
            prop_assert_eq!(
                &att,
                &ShortCircuit::Attached {
                    reservation: resv_orig,
                    attachments: expected_att,
                }
            );
            prop_assert!(!att.requires_execution());
            prop_assert!(att.is_short_circuited());
        }

        let mut set_a = ResultSet::new();
        set_a.register(result_id, body_a, peer, vec![1, 2, 3]);
        let mut set_b = ResultSet::new();
        set_b.register(result_id, body_b, peer, vec![4, 5, 6]);

        // Wrong reservation fails; original succeeds and is idempotent.
        prop_assert_eq!(
            coord.complete(req, resv_dup, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, resv_orig, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv_orig, set_a.clone()), Ok(()));
        prop_assert_eq!(
            coord.complete(req, resv_orig, set_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        // Duplicate after completion returns Cached.
        let cached = coord.observe(req, resv_dup, expires_at, now);
        prop_assert_eq!(cached, ShortCircuit::Cached { results: set_a.clone() });

        // Evicting cached results preserves ledger entry and prevents rerun.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert!(!coord.evict_results(&req, now));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, resv_dup, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv_orig }
        );
        prop_assert_eq!(
            coord.complete(req, resv_orig, set_a),
            Err(DedupError::OutcomeConflict)
        );
    }

    #[test]
    fn coordinator_expiry_saturation_and_pruning(
        capacity in 1usize..=6,
        now in 0u64..=10_000,
        ttl in 1u64..=1_000,
    ) {
        let mut coord = RequestCoordinator::new(capacity);
        let expires_at = now + ttl;

        // Observing an already-expired request returns Expired without inserting.
        prop_assert_eq!(
            coord.observe([0xFF; 32], [0xAA; 32], now, now),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.len(), 0);

        for i in 1..=capacity {
            let mut req = [0u8; 32];
            req[0] = i as u8;
            let resv = [i as u8; 32];
            prop_assert_eq!(
                coord.observe(req, resv, expires_at, now),
                ShortCircuit::NewWork { reservation: resv }
            );
        }
        prop_assert_eq!(coord.len(), capacity);

        // Full of unexpired items -> LedgerFull without evicting live items.
        let mut extra = [0u8; 32];
        extra[0] = (capacity + 1) as u8;
        prop_assert_eq!(
            coord.observe(extra, [99u8; 32], expires_at, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), capacity);

        // At expiry, existing item returns Expired and observe prunes expired entries for new work.
        let mut first_req = [0u8; 32];
        first_req[0] = 1;
        prop_assert_eq!(
            coord.observe(first_req, [1u8; 32], expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(
            coord.observe(extra, [99u8; 32], expires_at + ttl, expires_at),
            ShortCircuit::NewWork { reservation: [99u8; 32] }
        );
        prop_assert_eq!(coord.len(), 1);
    }

    #[test]
    fn reauthorization_blocks_revoked_responders(
        rid_a in any::<ResultId>(),
        rid_b in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<PeerKey>(),
        peer_b in any::<PeerKey>(),
    ) {
        prop_assume!(rid_a != rid_b);
        prop_assume!(peer_a != peer_b);

        let mut set = ResultSet::new();
        set.register(rid_a, body_a, peer_a, vec![1]);
        set.register(rid_b, body_b, peer_b, vec![2]);

        prop_assert!(reauthorize(&set, |_| true));
        prop_assert!(!reauthorize(&set, |p| *p != peer_b));

        let allowed = ShortCircuit::Cached { results: set.clone() }.reauthorized(|_| true);
        prop_assert_eq!(allowed, ShortCircuit::Cached { results: set.clone() });

        let denied = ShortCircuit::Cached { results: set }.reauthorized(|p| *p != peer_a);
        prop_assert_eq!(denied, ShortCircuit::ReauthorizationDenied);

        // Non-Cached verdicts pass through unchanged.
        prop_assert_eq!(
            ShortCircuit::Expired.reauthorized(|_| false),
            ShortCircuit::Expired
        );
    }
}
