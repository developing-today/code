//! Property-based tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Covers `ResultSet` registration semantics (`New`, `Merged`, `ConflictingBody`),
//! order-independent canonical digest invariance, `RequestCoordinator` lifecycle
//! (`NewWork`, `Attached`, `Cached`, `ResultEvicted`, `Expired`, `LedgerFull`),
//! completion idempotency vs conflict errors, `prune` live-item safety, and
//! `reauthorize` / `ShortCircuit::reauthorized` policy gating.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    /// `ResultSet::digest` is invariant to insertion order of distinct `(result_id, responder)`
    /// observations when body digests match, and rejects any conflicting body digest under an
    /// existing `result_id` without mutating the first recorded body.
    #[test]
    fn result_set_dedup_order_invariance_and_conflict_rejection(
        items in prop::collection::vec(
            (0u8..8u8, 1u8..=8u8, prop::collection::vec(any::<u8>(), 0..16)),
            1..20,
        ),
        conflict_body in any::<[u8; 32]>(),
    ) {
        // Assign one deterministic body digest per result_id bucket so all matching-ID
        // observations share the same body.
        let mut set_fwd = ResultSet::new();
        let mut set_rev = ResultSet::new();

        let normalized: Vec<([u8; 32], [u8; 32], PeerKey, Vec<u8>)> = items
            .into_iter()
            .map(|(rid_b, peer_b, proof)| ([rid_b; 32], [rid_b.wrapping_add(100); 32], [peer_b; 32], proof))
            .collect();

        // Keep only first proof per (result_id, peer) so both directions insert the same proof
        // bytes (register uses `or_insert`, preserving first-seen proof per responder).
        let mut deduped = Vec::new();
        let mut seen_pairs = BTreeSet::new();
        for item in normalized {
            if seen_pairs.insert((item.0, item.2)) {
                deduped.push(item);
            }
        }

        for (rid, body, peer, proof) in &deduped {
            let reg = set_fwd.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }
        for (rid, body, peer, proof) in deduped.iter().rev() {
            let reg = set_rev.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(reg, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(set_fwd.len(), set_rev.len());
        prop_assert_eq!(set_fwd.digest(), set_rev.digest());

        // Offering a different body digest for any existing result_id returns ConflictingBody
        // and leaves the set digest unchanged.
        if let Some((rid, body, _, _)) = deduped.first() {
            if conflict_body != *body {
                let before_digest = set_fwd.digest();
                let res = set_fwd.register(*rid, conflict_body, [0xEE; 32], vec![1, 2, 3]);
                prop_assert_eq!(res, Registration::ConflictingBody);
                prop_assert_eq!(set_fwd.digest(), before_digest);
                prop_assert_eq!(set_fwd.get(rid).unwrap().body_digest, *body);
            }
        }
    }

    /// `RequestCoordinator` attaches in-flight duplicates to the original reservation,
    /// enforces completion reservation & idempotency checks, serves cached results subject
    /// to `reauthorized`, reports `ResultEvicted` after cache eviction without rerunning,
    /// and never reruns at or after expiry.
    #[test]
    fn coordinator_lifecycle_eviction_expiry_and_reauthorization(
        req_id in any::<[u8; 32]>(),
        res_a in any::<[u8; 32]>(),
        res_b in any::<[u8; 32]>(),
        dup_count in 1u32..8u32,
        expires_at in 50u64..1_000u64,
        peer_seed in 1u8..=200u8,
    ) {
        prop_assume!(res_a != res_b);

        let now = 10u64;
        let mut coord = RequestCoordinator::new(4);

        // Unknown request cannot be completed.
        prop_assert_eq!(
            coord.complete(req_id, res_a, ResultSet::new()),
            Err(DedupError::UnknownWork)
        );

        // First observe starts new work under res_a.
        prop_assert_eq!(
            coord.observe(req_id, res_a, expires_at, now),
            ShortCircuit::NewWork { reservation: res_a }
        );

        // In-flight duplicates attach to res_a (even if caller passes res_b).
        for k in 1..=dup_count {
            prop_assert_eq!(
                coord.observe(req_id, res_b, expires_at, now),
                ShortCircuit::Attached {
                    reservation: res_a,
                    attachments: k,
                }
            );
        }

        // Evicting results before completion returns false.
        prop_assert!(!coord.evict_results(&req_id, now));

        // Completing with wrong reservation fails with ReservationMismatch.
        let mut results = ResultSet::new();
        let responder = [peer_seed; 32];
        results.register([1; 32], [2; 32], responder, vec![9, 9]);
        prop_assert_eq!(
            coord.complete(req_id, res_b, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Completing with res_a succeeds and is idempotent for identical results.
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_id, res_a, results.clone()), Ok(()));

        // Completing again with a different ResultSet fails with OutcomeConflict.
        let mut alt_results = ResultSet::new();
        alt_results.register([3; 32], [4; 32], responder, vec![8]);
        prop_assert_eq!(
            coord.complete(req_id, res_a, alt_results),
            Err(DedupError::OutcomeConflict)
        );

        // Subsequent observe returns Cached; reauthorized gates by current responder policy.
        let cached = coord.observe(req_id, res_b, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: results.clone() });
        prop_assert!(reauthorize(&results, |p| *p == responder));
        prop_assert!(!reauthorize(&results, |p| *p != responder));
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == responder),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|p| *p != responder),
            ShortCircuit::ReauthorizationDenied
        );

        // Evicting results while unexpired transitions to ResultEvicted (never reruns).
        prop_assert!(coord.evict_results(&req_id, now));
        prop_assert!(!coord.evict_results(&req_id, now));
        prop_assert_eq!(
            coord.observe(req_id, res_b, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_a }
        );

        // At or after expiry, observe returns Expired and prune removes the expired item.
        prop_assert_eq!(
            coord.observe(req_id, res_b, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at - 1), 0);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    /// `RequestCoordinator` enforces its capacity bound with `LedgerFull` instead of
    /// evicting unexpired live entries, and reclaims capacity only after `expires_at`.
    #[test]
    fn coordinator_capacity_never_evicts_live_items(
        capacity in 1usize..=6usize,
        expiry in 20u64..200u64,
    ) {
        let mut coord = RequestCoordinator::new(capacity);
        for i in 0..capacity {
            let req = [i as u8; 32];
            let res = [(i as u8).wrapping_add(100); 32];
            prop_assert_eq!(
                coord.observe(req, res, expiry, 10),
                ShortCircuit::NewWork { reservation: res }
            );
        }
        prop_assert_eq!(coord.len(), capacity);

        // One more distinct request while all entries are live returns LedgerFull.
        let extra_req = [0xFF; 32];
        let extra_res = [0xFE; 32];
        prop_assert_eq!(
            coord.observe(extra_req, extra_res, expiry + 50, 10),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), capacity);

        // Once the earlier entries expire, observing a new request prunes them and succeeds.
        prop_assert_eq!(
            coord.observe(extra_req, extra_res, expiry + 50, expiry),
            ShortCircuit::NewWork { reservation: extra_res }
        );
        prop_assert_eq!(coord.len(), 1);
    }
}
