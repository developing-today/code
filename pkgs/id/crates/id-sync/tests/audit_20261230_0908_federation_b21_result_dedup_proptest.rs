//! Property-based tests for `federation::slices::b21_result_dedup`
//! (`id-sync` crate audit, Refs #4406, Refs #25105).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn result_set_dedup_is_order_independent_and_preserves_provenance(
        items in prop::collection::vec(
            (
                any::<[u8; 32]>(),
                any::<[u8; 32]>(),
                any::<[u8; 32]>(),
                prop::collection::vec(any::<u8>(), 0..24),
            ),
            0..16,
        ),
    ) {
        // Ensure each result_id uses one consistent body_digest so forward and
        // reverse registration order test pure CRDT commutativity.
        let mut canonical_body = std::collections::BTreeMap::new();
        let normalized: Vec<_> = items
            .into_iter()
            .map(|(rid, body, peer, proof)| {
                let b = *canonical_body.entry(rid).or_insert(body);
                (rid, b, peer, proof)
            })
            .collect();

        // Keep one canonical proof per (rid, peer) because first proof wins.
        let mut seen_pair = std::collections::BTreeSet::new();
        let dedup_pairs: Vec<_> = normalized
            .into_iter()
            .filter(|(rid, _, peer, _)| seen_pair.insert((*rid, *peer)))
            .collect();

        let mut fwd = ResultSet::new();
        for (rid, body, peer, proof) in &dedup_pairs {
            let outcome = fwd.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(outcome, Registration::New | Registration::Merged));
        }

        let mut rev = ResultSet::new();
        for (rid, body, peer, proof) in dedup_pairs.iter().rev() {
            let outcome = rev.register(*rid, *body, *peer, proof.clone());
            prop_assert!(matches!(outcome, Registration::New | Registration::Merged));
        }

        prop_assert_eq!(fwd.len(), rev.len());
        prop_assert_eq!(fwd.is_empty(), fwd.len() == 0);
        prop_assert_eq!(fwd.total_provenance_count(), rev.total_provenance_count());
        prop_assert_eq!(fwd.total_provenance_count(), dedup_pairs.len());
        prop_assert_eq!(fwd.digest(), rev.digest());

        for (rid, _, peer, _) in &dedup_pairs {
            let entry = fwd.get(rid).expect("registered result must exist");
            prop_assert!(entry.has_responder(peer));
            prop_assert!(!entry.canonical_bytes().is_empty());
        }
    }

    #[test]
    fn result_set_rejects_conflicting_body_without_mutating_entry(
        rid in any::<[u8; 32]>(),
        body_a in any::<[u8; 32]>(),
        body_b in any::<[u8; 32]>(),
        peer_a in any::<[u8; 32]>(),
        peer_b in any::<[u8; 32]>(),
        proof_a in prop::collection::vec(any::<u8>(), 1..16),
        proof_b in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        prop_assume!(body_a != body_b);
        prop_assume!(peer_a != peer_b);

        let mut set = ResultSet::new();
        prop_assert_eq!(set.register(rid, body_a, peer_a, proof_a), Registration::New);
        let digest_before = set.digest();

        prop_assert_eq!(
            set.register(rid, body_b, peer_b, proof_b),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.digest(), digest_before);
        let entry = set.get(&rid).expect("original entry must remain");
        prop_assert_eq!(entry.body_digest, body_a);
        prop_assert!(entry.has_responder(&peer_a));
        prop_assert!(!entry.has_responder(&peer_b));
        prop_assert_eq!(entry.provenance_count(), 1);
    }

    #[test]
    fn request_coordinator_short_circuit_eviction_reauth_and_prune(
        req_a in any::<[u8; 32]>(),
        req_b in any::<[u8; 32]>(),
        res_a in any::<[u8; 32]>(),
        res_b in any::<[u8; 32]>(),
        result_id in any::<[u8; 32]>(),
        body_digest in any::<[u8; 32]>(),
        responder in any::<[u8; 32]>(),
        now in 1_000u64..1_000_000u64,
        ttl in 10u64..10_000u64,
    ) {
        prop_assume!(req_a != req_b);
        prop_assume!(res_a != res_b);

        let expires_at = now.saturating_add(ttl);
        let mut coord = RequestCoordinator::new(1);
        prop_assert_eq!(coord.capacity(), 1);
        prop_assert!(coord.is_empty());

        // Completing unknown work fails cleanly.
        prop_assert_eq!(
            coord.complete(req_a, res_a, ResultSet::new()),
            Err(DedupError::UnknownWork)
        );

        // First observe starts NewWork.
        prop_assert_eq!(
            coord.observe(req_a, res_a, expires_at, now),
            ShortCircuit::NewWork { reservation: res_a }
        );
        prop_assert_eq!(coord.len(), 1);
        prop_assert_eq!(coord.in_flight_count(), 1);

        // In-flight duplicate attaches and reuses original reservation.
        prop_assert_eq!(
            coord.observe(req_a, res_b, expires_at, now),
            ShortCircuit::Attached {
                reservation: res_a,
                attachments: 1,
            }
        );

        // Distinct request at full capacity returns LedgerFull.
        prop_assert_eq!(
            coord.observe(req_b, res_b, expires_at, now),
            ShortCircuit::LedgerFull
        );

        // Mismatched reservation on complete returns ReservationMismatch.
        let mut results = ResultSet::new();
        let _ = results.register(result_id, body_digest, responder, vec![1, 2, 3]);
        prop_assert_eq!(
            coord.complete(req_a, res_b, results.clone()),
            Err(DedupError::ReservationMismatch)
        );

        // Matching reservation completes and is idempotent.
        prop_assert_eq!(coord.complete(req_a, res_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req_a, res_a, results.clone()), Ok(()));
        prop_assert_eq!(coord.completed_count(), 1);
        prop_assert_eq!(coord.in_flight_count(), 0);

        // Different outcome on completed work returns OutcomeConflict.
        prop_assert_eq!(
            coord.complete(req_a, res_a, ResultSet::new()),
            Err(DedupError::OutcomeConflict)
        );

        // Cached observation respects reauthorization gate.
        let cached = coord.observe(req_a, res_b, expires_at, now);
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

        // Evicting cached results preserves ledger entry and reports ResultEvicted.
        prop_assert!(coord.evict_results(&req_a, now));
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req_a, res_b, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: res_a }
        );

        // At expiry, observe reports Expired and prune reclaims capacity.
        prop_assert_eq!(
            coord.observe(req_a, res_a, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }
}
