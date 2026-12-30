#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Run 188 (`Gemini`, `2026-12-30T00:46:20Z`, seed `47100f25229f476f`).
//! Refs #10210.

#[allow(dead_code)]
#[path = "../src/federation/slices/b21_result_dedup.rs"]
mod b21_result_dedup;

use b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_digest_is_order_invariant_and_rejects_body_conflict(
        result_id in prop::array::uniform32(any::<u8>()),
        body_digest in prop::array::uniform32(any::<u8>()),
        conflict_byte in any::<u8>(),
        responders in prop::collection::vec(
            (prop::array::uniform32(any::<u8>()), prop::collection::vec(any::<u8>(), 1..=32)),
            1..=8
        ),
    ) {
        let mut forward = ResultSet::new();
        for (idx, (peer, proof)) in responders.iter().enumerate() {
            let outcome = forward.register(result_id, body_digest, *peer, proof.clone());
            if idx == 0 {
                prop_assert_eq!(outcome, Registration::New);
            } else {
                prop_assert_eq!(outcome, Registration::Merged);
            }
        }

        // Deduplicate by first-seen peer to match `entry(responder).or_insert(proof)` semantics
        // when testing distinct responder permutations.
        let mut unique_peers: Vec<([u8; 32], Vec<u8>)> = Vec::new();
        for (peer, proof) in &responders {
            if !unique_peers.iter().any(|(p, _)| p == peer) {
                unique_peers.push((*peer, proof.clone()));
            }
        }
        let mut reversed = ResultSet::new();
        for (peer, proof) in unique_peers.iter().rev() {
            let _ = reversed.register(result_id, body_digest, *peer, proof.clone());
        }

        prop_assert_eq!(forward.len(), 1);
        prop_assert_eq!(forward.total_provenance_count(), unique_peers.len());
        prop_assert_eq!(forward.digest(), reversed.digest());

        let mut bad_body = body_digest;
        bad_body[0] = body_digest[0].wrapping_add(conflict_byte | 1);
        let digest_before = forward.digest();
        let count_before = forward.total_provenance_count();
        prop_assert_eq!(
            forward.register(result_id, bad_body, [0xEE; 32], vec![1, 2, 3]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(forward.digest(), digest_before);
        prop_assert_eq!(forward.total_provenance_count(), count_before);
    }

    #[test]
    fn coordinator_lifecycle_attach_complete_evict_and_expire(
        req in prop::array::uniform32(any::<u8>()),
        res1 in prop::array::uniform32(any::<u8>()),
        res2 in prop::array::uniform32(any::<u8>()),
        now in 1_000u64..1_000_000u64,
        ttl in 1u64..10_000u64,
        attach_count in 1u32..=8u32,
        peer in prop::array::uniform32(any::<u8>()),
    ) {
        prop_assume!(res1 != res2);
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(4);

        let first = coord.observe(req, res1, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: res1 });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        for expected in 1..=attach_count {
            let dup = coord.observe(req, res2, expires_at, now);
            prop_assert_eq!(
                &dup,
                &ShortCircuit::Attached {
                    reservation: res1,
                    attachments: expected,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        let mut results = ResultSet::new();
        results.register([1; 32], [2; 32], peer, vec![9, 8, 7]);

        prop_assert_eq!(
            coord.complete(req, res2, results.clone()),
            Err(DedupError::ReservationMismatch)
        );
        prop_assert_eq!(coord.complete(req, res1, results.clone()), Ok(()));
        // Idempotent completion with identical results succeeds.
        prop_assert_eq!(coord.complete(req, res1, results.clone()), Ok(()));
        // Conflicting result set under same reservation is rejected.
        let mut other = ResultSet::new();
        other.register([3; 32], [4; 32], peer, vec![1]);
        prop_assert_eq!(
            coord.complete(req, res1, other),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.completed_count(), 1);

        let cached = coord.observe(req, res2, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: results.clone() });
        prop_assert!(cached.is_short_circuited());

        // Eviction preserves ledger entry through expiry without rerunning.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, res2, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res1 }
        );

        // At expiry, observe returns Expired and prune removes the entry.
        prop_assert_eq!(coord.observe(req, res2, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn coordinator_capacity_and_reauthorization_policy(
        capacity in 1usize..=6usize,
        now in 1_000u64..100_000u64,
        ttl in 1u64..1_000u64,
        peers in prop::collection::vec(prop::array::uniform32(any::<u8>()), 1..=5),
        deny_first in any::<bool>(),
    ) {
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(capacity);
        prop_assert_eq!(coord.capacity(), capacity);

        for i in 0..capacity {
            let mut req = [0u8; 32];
            req[0] = u8::try_from(i).unwrap();
            let res = [u8::try_from(i + 100).unwrap(); 32];
            prop_assert_eq!(
                coord.observe(req, res, expires_at, now),
                ShortCircuit::NewWork { reservation: res }
            );
        }
        prop_assert_eq!(coord.len(), capacity);

        // Full of unexpired items -> LedgerFull without evicting live state.
        let overflow_req = [0xFF; 32];
        let overflow_res = [0xEE; 32];
        prop_assert_eq!(
            coord.observe(overflow_req, overflow_res, expires_at, now),
            ShortCircuit::LedgerFull
        );
        prop_assert_eq!(coord.len(), capacity);

        // After expiry of existing items, observe prunes and admits new work.
        prop_assert_eq!(
            coord.observe(overflow_req, overflow_res, expires_at + ttl, expires_at),
            ShortCircuit::NewWork { reservation: overflow_res }
        );
        prop_assert_eq!(coord.len(), 1);

        // Reauthorization gate matches `reauthorize` over all provenance responders.
        let mut results = ResultSet::new();
        for peer in &peers {
            let _ = results.register([7; 32], [8; 32], *peer, vec![42]);
        }
        let blocked_peer = peers[0];
        let allowed_fn = |p: &[u8; 32]| !deny_first || *p != blocked_peer;
        let expected_ok = reauthorize(&results, allowed_fn);
        prop_assert_eq!(expected_ok, !deny_first);

        let verdict = ShortCircuit::Cached { results: results.clone() }.reauthorized(allowed_fn);
        if expected_ok {
            prop_assert_eq!(verdict, ShortCircuit::Cached { results });
        } else {
            prop_assert_eq!(verdict, ShortCircuit::ReauthorizationDenied);
        }
    }
}
