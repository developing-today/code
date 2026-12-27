//! Property-based tests for `id_sync::federation::slices::b21_result_dedup` (Refs #10210).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

fn id32(seed: u8, tag: u8) -> [u8; 32] {
    let mut out = [seed; 32];
    out[0] = seed;
    out[31] = tag;
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn result_set_dedup_provenance_merge_and_digest_order_invariance(
        res_seed in any::<u8>(),
        body_seed in any::<u8>(),
        peer_seeds in prop::collection::vec(1u8..20, 2..6),
    ) {
        let result_id = id32(res_seed, 1);
        let body_digest = id32(body_seed, 2);
        let alt_body = id32(body_seed.wrapping_add(1), 2);

        let mut set_fwd = ResultSet::new();
        let mut set_rev = ResultSet::new();

        for (idx, &p) in peer_seeds.iter().enumerate() {
            let reg = set_fwd.register(result_id, body_digest, id32(p, 9), vec![p, 1]);
            if idx == 0 {
                prop_assert_eq!(reg, Registration::New);
            } else {
                prop_assert_eq!(reg, Registration::Merged);
            }
        }
        for &p in peer_seeds.iter().rev() {
            let _ = set_rev.register(result_id, body_digest, id32(p, 9), vec![p, 1]);
        }

        // Order-invariant coherent digest and provenance counts.
        prop_assert_eq!(set_fwd.digest(), set_rev.digest());
        prop_assert_eq!(set_fwd.len(), 1);
        prop_assert!(!set_fwd.is_empty());

        let entry = set_fwd.get(&result_id).unwrap();
        prop_assert_eq!(set_fwd.total_provenance_count(), entry.provenance_count());
        for &p in &peer_seeds {
            prop_assert!(entry.has_responder(&id32(p, 9)));
        }

        // Conflicting body digest for the same result_id is refused without mutating entry.
        let before = set_fwd.digest();
        prop_assert_eq!(
            set_fwd.register(result_id, alt_body, id32(99, 9), vec![99]),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set_fwd.digest(), before);

        // Reauthorization fails closed when any attesting responder is denied.
        let denied_peer: PeerKey = id32(peer_seeds[0], 9);
        prop_assert!(reauthorize(&set_fwd, |_| true));
        prop_assert!(!reauthorize(&set_fwd, |p| *p != denied_peer));
    }

    #[test]
    fn coordinator_in_flight_attachment_completion_eviction_and_reauth(
        req_seed in any::<u8>(),
        resv_seed in any::<u8>(),
        now in 10u64..10_000,
        ttl in 5u64..5_000,
        dup_count in 1u64..6,
    ) {
        let req = id32(req_seed, 1);
        let resv = id32(resv_seed, 2);
        let wrong_resv = id32(resv_seed.wrapping_add(1), 2);
        let expires_at = now.saturating_add(ttl);

        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        // First sight starts new work.
        let first = coord.observe(req, resv, expires_at, now);
        prop_assert_eq!(&first, &ShortCircuit::NewWork { reservation: resv });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.in_flight_count(), 1);

        // In-flight duplicates attach to the original reservation.
        for k in 1..=dup_count {
            let dup = coord.observe(req, wrong_resv, expires_at, now);
            prop_assert_eq!(
                &dup,
                &ShortCircuit::Attached {
                    reservation: resv,
                    attachments: k as u32,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        // Wrong reservation or unknown request fails closed on complete().
        let mut results = ResultSet::new();
        let responder = id32(7, 9);
        results.register(id32(1, 3), id32(2, 4), responder, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(id32(req_seed.wrapping_add(1), 1), resv, results.clone()),
            Err(DedupError::UnknownWork)
        );
        prop_assert_eq!(
            coord.complete(req, wrong_resv, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Completion is idempotent for identical results and rejects conflicting outcomes.
        prop_assert_eq!(coord.complete(req, resv, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv, results.clone()), Ok(()));
        let mut other_results = ResultSet::new();
        other_results.register(id32(9, 3), id32(8, 4), responder, vec![9]);
        prop_assert_eq!(
            coord.complete(req, resv, other_results),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.completed_count(), 1);

        // Completed duplicate returns cached set and obeys reauthorization.
        let cached = coord.observe(req, wrong_resv, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: results.clone() });
        prop_assert!(cached.is_short_circuited());
        prop_assert_eq!(
            cached.clone().reauthorized(|p| *p == responder),
            ShortCircuit::Cached { results }
        );
        prop_assert_eq!(
            cached.reauthorized(|_| false),
            ShortCircuit::ReauthorizationDenied
        );

        // Eviction preserves ledger state so duplicates see ResultEvicted, never a rerun.
        prop_assert!(coord.evict_results(&req, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, wrong_resv, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv }
        );

        // At/after expiry: Expired, and prune() reclaims the slot.
        prop_assert_eq!(coord.observe(req, resv, expires_at, expires_at), ShortCircuit::Expired);
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn coordinator_capacity_and_state_count_conservation(
        capacity in 1usize..8,
        now in 10u64..10_000,
    ) {
        let mut coord = RequestCoordinator::new(capacity);
        let expires_at = now.saturating_add(100);
        for i in 0..capacity {
            let v = coord.observe(id32(i as u8, 1), id32(i as u8, 2), expires_at, now);
            prop_assert_eq!(v, ShortCircuit::NewWork { reservation: id32(i as u8, 2) });
        }
        prop_assert_eq!(
            coord.len(),
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count()
        );
        // Live capacity full refuses new work without evicting live state.
        prop_assert_eq!(
            coord.observe(id32(250, 1), id32(250, 2), expires_at, now),
            ShortCircuit::LedgerFull
        );
    }
}
