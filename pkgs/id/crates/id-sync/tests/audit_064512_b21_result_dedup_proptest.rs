//! Property-based tests for `federation::slices::b21_result_dedup`
//! (Run 146 audit, Refs #10210, #9106, #4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b21_result_dedup.rs"]
mod b21;

use std::collections::BTreeSet;

use b21::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn arb_small_key() -> impl Strategy<Value = [u8; 32]> {
    any::<u8>().prop_map(|b| {
        let mut out = [0_u8; 32];
        out[0] = b;
        out[31] = b.wrapping_mul(31);
        out
    })
}

fn arb_result_group() -> impl Strategy<Value = (ResultId, [u8; 32], Vec<(PeerKey, Vec<u8>)>)> {
    (
        arb_small_key(),
        any::<[u8; 32]>(),
        prop::collection::vec((arb_small_key(), prop::collection::vec(any::<u8>(), 0..=16)), 1..=5),
    )
}

proptest! {
    #[test]
    fn result_set_digest_is_insertion_order_independent_for_distinct_responders(
        groups in prop::collection::vec(arb_result_group(), 1..=6)
    ) {
        // Deduplicate result_ids and responders so every observation has a unique (id, responder)
        // with a consistent body_digest per id.
        let mut seen_ids = BTreeSet::new();
        let mut flat: Vec<(ResultId, [u8; 32], PeerKey, Vec<u8>)> = Vec::new();
        for (id, body, provs) in groups {
            if !seen_ids.insert(id) {
                continue;
            }
            let mut seen_peers = BTreeSet::new();
            for (peer, proof) in provs {
                if seen_peers.insert(peer) {
                    flat.push((id, body, peer, proof));
                }
            }
        }

        let mut forward = ResultSet::new();
        let mut first_seen = BTreeSet::new();
        for (id, body, peer, proof) in &flat {
            let outcome = forward.register(*id, *body, *peer, proof.clone());
            if first_seen.insert(*id) {
                prop_assert_eq!(outcome, Registration::New);
            } else {
                prop_assert_eq!(outcome, Registration::Merged);
            }
        }

        let mut reverse = ResultSet::new();
        for (id, body, peer, proof) in flat.iter().rev() {
            let _ = reverse.register(*id, *body, *peer, proof.clone());
        }

        prop_assert_eq!(forward.len(), seen_ids.len());
        prop_assert_eq!(forward.total_provenance_count(), flat.len());
        prop_assert_eq!(forward.digest(), reverse.digest());
        prop_assert_eq!(&forward, &reverse);
    }

    #[test]
    fn conflicting_body_digest_is_refused_without_mutating_entry(
        id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        xor_mask in 1_u8..=u8::MAX,
        p1 in any::<PeerKey>(),
        p2 in any::<PeerKey>(),
        proof1 in prop::collection::vec(any::<u8>(), 0..=16),
        proof2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let mut body_b = body_a;
        body_b[0] ^= xor_mask;

        let mut set = ResultSet::new();
        prop_assert_eq!(set.register(id, body_a, p1, proof1), Registration::New);
        let digest_before = set.digest();

        prop_assert_eq!(
            set.register(id, body_b, p2, proof2),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.digest(), digest_before);
        let entry = set.get(&id).unwrap();
        prop_assert_eq!(entry.body_digest, body_a);
        prop_assert_eq!(entry.provenance_count(), 1);
        prop_assert!(entry.has_responder(&p1));
        if p2 != p1 {
            prop_assert!(!entry.has_responder(&p2));
        }
    }

    #[test]
    fn coordinator_attaches_in_flight_duplicates_and_enforces_reservation_and_idempotency(
        req in any::<RequestId>(),
        resv_orig in any::<ReservationId>(),
        resv_dup in any::<ReservationId>(),
        now in 0_u64..1_000_000,
        ttl in 1_u64..10_000,
        dup_count in 1_usize..=12,
        r_id in any::<ResultId>(),
        body_a in any::<[u8; 32]>(),
        xor_mask in 1_u8..=u8::MAX,
        peer in any::<PeerKey>(),
    ) {
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(4);

        let first = coord.observe(req, resv_orig, expires_at, now);
        prop_assert_eq!(first, ShortCircuit::NewWork { reservation: resv_orig });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());

        for idx in 1..=dup_count {
            let expected_attachments = u32::try_from(idx).unwrap();
            let dup = coord.observe(req, resv_dup, expires_at, now);
            prop_assert_eq!(
                dup,
                ShortCircuit::Attached {
                    reservation: resv_orig,
                    attachments: expected_attachments,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        let mut results_a = ResultSet::new();
        results_a.register(r_id, body_a, peer, vec![1, 2, 3]);

        let mut wrong_resv = resv_orig;
        wrong_resv[0] ^= xor_mask;
        prop_assert_eq!(
            coord.complete(req, wrong_resv, results_a.clone()),
            Err(DedupError::ReservationMismatch)
        );

        prop_assert_eq!(coord.complete(req, resv_orig, results_a.clone()), Ok(()));
        // Idempotent completion with identical ResultSet succeeds.
        prop_assert_eq!(coord.complete(req, resv_orig, results_a.clone()), Ok(()));

        // Conflicting completion under same reservation is refused.
        let mut body_b = body_a;
        body_b[0] ^= xor_mask;
        let mut results_b = ResultSet::new();
        results_b.register(r_id, body_b, peer, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(req, resv_orig, results_b),
            Err(DedupError::OutcomeConflict)
        );

        let cached = coord.observe(req, resv_dup, expires_at, now);
        prop_assert_eq!(cached, ShortCircuit::Cached { results: results_a });
    }

    #[test]
    fn eviction_expiry_and_capacity_bounds_never_rerun_or_exceed_capacity(
        capacity in 1_usize..=6,
        req_seeds in prop::collection::vec(any::<u8>(), 1..=14),
        now in 0_u64..1_000_000,
        ttl in 1_u64..10_000,
    ) {
        let expires_at = now + ttl;
        let mut coord = RequestCoordinator::new(capacity);
        let mut accepted: Vec<(RequestId, ReservationId)> = Vec::new();

        for seed in req_seeds {
            let req = [seed; 32];
            let resv = [seed.wrapping_add(1); 32];
            let verdict = coord.observe(req, resv, expires_at, now);
            prop_assert!(coord.len() <= coord.capacity());
            prop_assert_eq!(
                coord.in_flight_count() + coord.completed_count() + coord.evicted_count(),
                coord.len()
            );
            if matches!(verdict, ShortCircuit::NewWork { .. }) {
                accepted.push((req, resv));
            }
        }

        if let Some(&(req, resv)) = accepted.first() {
            let empty = ResultSet::new();
            prop_assert_eq!(coord.complete(req, resv, empty.clone()), Ok(()));
            prop_assert!(coord.evict_results(&req, now));
            // Evicted items report ResultEvicted and never rerun or accept new completion.
            prop_assert_eq!(
                coord.observe(req, [0xFF; 32], expires_at, now),
                ShortCircuit::ResultEvicted { reservation: resv }
            );
            prop_assert_eq!(
                coord.complete(req, resv, empty),
                Err(DedupError::OutcomeConflict)
            );
            // At expiry, observe reports Expired and evict_results returns false.
            prop_assert_eq!(
                coord.observe(req, [0xAA; 32], expires_at, expires_at),
                ShortCircuit::Expired
            );
            prop_assert!(!coord.evict_results(&req, expires_at));
        }

        let removed = coord.prune(expires_at);
        prop_assert_eq!(removed, accepted.len());
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn reauthorize_blocks_cached_release_when_any_responder_revoked(
        responders in prop::collection::vec(arb_small_key(), 1..=6),
        revoked_flags in prop::collection::vec(any::<bool>(), 1..=6),
        r_id in any::<ResultId>(),
        body in any::<[u8; 32]>(),
    ) {
        let mut set = ResultSet::new();
        let mut present = BTreeSet::new();
        for peer in &responders {
            set.register(r_id, body, *peer, vec![42]);
            present.insert(*peer);
        }

        let mut revoked = BTreeSet::new();
        for (peer, is_revoked) in responders.iter().zip(revoked_flags.iter()) {
            if *is_revoked {
                revoked.insert(*peer);
            }
        }

        let expected_allowed = present.is_disjoint(&revoked);
        prop_assert_eq!(reauthorize(&set, |p| !revoked.contains(p)), expected_allowed);

        let verdict = ShortCircuit::Cached {
            results: set.clone(),
        }
        .reauthorized(|p| !revoked.contains(p));
        if expected_allowed {
            prop_assert_eq!(verdict, ShortCircuit::Cached { results: set });
        } else {
            prop_assert_eq!(verdict, ShortCircuit::ReauthorizationDenied);
        }

        // Non-Cached verdicts pass through unchanged even under deny-all policy.
        prop_assert_eq!(ShortCircuit::Expired.reauthorized(|_| false), ShortCircuit::Expired);
        prop_assert_eq!(
            ShortCircuit::LedgerFull.reauthorized(|_| false),
            ShortCircuit::LedgerFull
        );
    }
}
