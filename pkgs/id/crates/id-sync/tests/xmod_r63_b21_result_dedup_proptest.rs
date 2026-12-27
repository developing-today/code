//! Run 63 property-based audit tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Covers:
//! - Canonical byte encoding and SHA-256 coherent-set digest order independence.
//! - Result deduplication, body-digest conflict rejection, and first-proof retention.
//! - `RequestCoordinator` lifecycle invariants (in-flight attachment, reservation
//!   preservation, idempotent completion, conflict detection, result eviction, expiry).
//! - Capacity-0 / full-ledger refusal and automatic pruning recovery on expiry.
//! - Per-responder `reauthorize` and `ShortCircuit::reauthorized` policy gating.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};
use proptest::prelude::*;
use sha2::{Digest, Sha256};

const RESULT_SET_DOMAIN: &[u8] = b"id-atlas/b21/result-set/v1";

fn id32(seed: u8) -> [u8; 32] {
    [seed; 32]
}

proptest! {
    #[test]
    fn result_set_canonical_bytes_and_digest_are_order_independent(
        records in proptest::collection::vec(
            (any::<u8>(), any::<u8>(), any::<u8>(), proptest::collection::vec(any::<u8>(), 0..=24)),
            0..=16,
        )
    ) {
        let mut body_by_result = std::collections::BTreeMap::<u8, [u8; 32]>::new();
        let mut normalized = Vec::with_capacity(records.len());
        for (rid_byte, body_byte, peer_byte, proof) in records {
            let body = *body_by_result.entry(rid_byte).or_insert_with(|| id32(body_byte));
            normalized.push((id32(rid_byte), body, id32(peer_byte), proof));
        }

        let mut first_proof = std::collections::BTreeMap::<(ResultId, PeerKey), Vec<u8>>::new();
        for (rid, _body, peer, proof) in &normalized {
            first_proof.entry((*rid, *peer)).or_insert_with(|| proof.clone());
        }
        let consistent: Vec<(ResultId, [u8; 32], PeerKey, Vec<u8>)> = normalized
            .into_iter()
            .map(|(rid, body, peer, _)| {
                let proof = first_proof.get(&(rid, peer)).cloned().unwrap_or_default();
                (rid, body, peer, proof)
            })
            .collect();

        let mut forward = ResultSet::new();
        for (rid, body, peer, proof) in &consistent {
            let outcome = forward.register(*rid, *body, *peer, proof.clone());
            prop_assert_ne!(outcome, Registration::ConflictingBody);
        }

        let mut reversed = ResultSet::new();
        for (rid, body, peer, proof) in consistent.iter().rev() {
            let outcome = reversed.register(*rid, *body, *peer, proof.clone());
            prop_assert_ne!(outcome, Registration::ConflictingBody);
        }

        prop_assert_eq!(&forward, &reversed);
        prop_assert_eq!(forward.len(), reversed.len());
        prop_assert_eq!(forward.is_empty(), forward.len() == 0);
        prop_assert_eq!(forward.total_provenance_count(), reversed.total_provenance_count());
        prop_assert_eq!(forward.digest(), reversed.digest());

        let mut hasher = Sha256::new();
        hasher.update(RESULT_SET_DOMAIN);
        let mut prev_id: Option<ResultId> = None;
        let mut counted_prov = 0usize;
        for entry in forward.entries() {
            if let Some(prev) = prev_id {
                prop_assert!(prev < entry.result_id);
            }
            prev_id = Some(entry.result_id);
            counted_prov = counted_prov.saturating_add(entry.provenance_count());

            let mut expected_bytes = Vec::new();
            expected_bytes.extend_from_slice(&entry.result_id);
            expected_bytes.extend_from_slice(&entry.body_digest);
            let prov_len = u32::try_from(entry.provenance.len()).unwrap_or(u32::MAX);
            expected_bytes.extend_from_slice(&prov_len.to_be_bytes());
            for (responder, proof) in &entry.provenance {
                prop_assert!(entry.has_responder(responder));
                expected_bytes.extend_from_slice(responder);
                let proof_len = u32::try_from(proof.len()).unwrap_or(u32::MAX);
                expected_bytes.extend_from_slice(&proof_len.to_be_bytes());
                expected_bytes.extend_from_slice(proof);
            }
            prop_assert_eq!(entry.canonical_bytes(), expected_bytes.clone());
            hasher.update(&expected_bytes);
        }
        let expected_digest: [u8; 32] = hasher.finalize().into();
        prop_assert_eq!(forward.total_provenance_count(), counted_prov);
        prop_assert_eq!(forward.digest(), expected_digest);
    }

    #[test]
    fn result_set_rejects_body_conflict_and_retains_first_proof(
        rid_byte in any::<u8>(),
        body_a_byte in any::<u8>(),
        body_b_byte in any::<u8>(),
        peer_a_byte in any::<u8>(),
        peer_b_byte in any::<u8>(),
        proof_a in proptest::collection::vec(any::<u8>(), 0..=32),
        proof_a2 in proptest::collection::vec(any::<u8>(), 0..=32),
        proof_b in proptest::collection::vec(any::<u8>(), 0..=32),
    ) {
        prop_assume!(body_a_byte != body_b_byte);
        prop_assume!(peer_a_byte != peer_b_byte);

        let rid = id32(rid_byte);
        let body_a = id32(body_a_byte);
        let body_b = id32(body_b_byte);
        let peer_a = id32(peer_a_byte);
        let peer_b = id32(peer_b_byte);

        let mut set = ResultSet::new();
        prop_assert!(set.is_empty());
        prop_assert_eq!(set.register(rid, body_a, peer_a, proof_a.clone()), Registration::New);
        let digest_after_first = set.digest();

        prop_assert_eq!(
            set.register(rid, body_b, peer_b, proof_b.clone()),
            Registration::ConflictingBody
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 1);
        prop_assert_eq!(set.digest(), digest_after_first);

        prop_assert_eq!(
            set.register(rid, body_a, peer_a, proof_a2),
            Registration::Merged
        );
        prop_assert_eq!(set.digest(), digest_after_first);
        if let Some(entry) = set.get(&rid) {
            prop_assert_eq!(entry.provenance.get(&peer_a), Some(&proof_a));
            prop_assert_eq!(entry.provenance_count(), 1);
        } else {
            prop_assert!(false, "expected entry for registered result_id");
        }

        prop_assert_eq!(
            set.register(rid, body_a, peer_b, proof_b.clone()),
            Registration::Merged
        );
        prop_assert_eq!(set.len(), 1);
        prop_assert_eq!(set.total_provenance_count(), 2);
        if let Some(entry) = set.get(&rid) {
            prop_assert!(entry.has_responder(&peer_a));
            prop_assert!(entry.has_responder(&peer_b));
            prop_assert_eq!(entry.provenance.get(&peer_b), Some(&proof_b));
        } else {
            prop_assert!(false, "expected entry after second responder merge");
        }
    }

    #[test]
    fn coordinator_lifecycle_preserves_reservation_and_blocks_reruns(
        req_byte in any::<u8>(),
        other_req_byte in any::<u8>(),
        resv_byte in any::<u8>(),
        wrong_resv_byte in any::<u8>(),
        attach_count in 1u8..=8,
        now in 0u64..10_000,
        ttl in 10u64..10_000,
    ) {
        prop_assume!(req_byte != other_req_byte);
        prop_assume!(resv_byte != wrong_resv_byte);

        let req: RequestId = id32(req_byte);
        let other_req: RequestId = id32(other_req_byte);
        let resv: ReservationId = id32(resv_byte);
        let wrong_resv: ReservationId = id32(wrong_resv_byte);
        let expires_at = now.saturating_add(ttl);

        let mut coord = RequestCoordinator::new(4);
        prop_assert!(coord.is_empty());
        prop_assert_eq!(coord.capacity(), 4);

        let first = coord.observe(req, resv, expires_at, now);
        prop_assert_eq!(first.clone(), ShortCircuit::NewWork { reservation: resv });
        prop_assert!(first.requires_execution());
        prop_assert!(!first.is_short_circuited());
        prop_assert_eq!(coord.len(), 1);
        prop_assert_eq!(coord.in_flight_count(), 1);
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 0);

        for step in 1..=u32::from(attach_count) {
            let dup = coord.observe(req, wrong_resv, expires_at.saturating_add(50), now);
            prop_assert_eq!(
                dup.clone(),
                ShortCircuit::Attached {
                    reservation: resv,
                    attachments: step,
                }
            );
            prop_assert!(!dup.requires_execution());
            prop_assert!(dup.is_short_circuited());
        }

        let mut set_a = ResultSet::new();
        set_a.register(id32(1), id32(2), id32(3), vec![1, 2, 3]);
        let mut set_b = ResultSet::new();
        set_b.register(id32(4), id32(5), id32(6), vec![4, 5, 6]);

        prop_assert_eq!(
            coord.complete(other_req, resv, set_a.clone()),
            Err(DedupError::UnknownWork)
        );
        prop_assert_eq!(
            coord.complete(req, wrong_resv, set_a.clone()),
            Err(DedupError::ReservationMismatch)
        );

        prop_assert!(!coord.evict_results(&req, now));

        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(coord.complete(req, resv, set_a.clone()), Ok(()));
        prop_assert_eq!(
            coord.complete(req, resv, set_b),
            Err(DedupError::OutcomeConflict)
        );
        prop_assert_eq!(coord.in_flight_count(), 0);
        prop_assert_eq!(coord.completed_count(), 1);

        let cached = coord.observe(req, wrong_resv, expires_at, now);
        prop_assert_eq!(cached.clone(), ShortCircuit::Cached { results: set_a.clone() });
        prop_assert!(!cached.requires_execution());
        prop_assert!(cached.is_short_circuited());

        prop_assert!(coord.evict_results(&req, now));
        prop_assert!(!coord.evict_results(&req, now));
        prop_assert_eq!(coord.completed_count(), 0);
        prop_assert_eq!(coord.evicted_count(), 1);
        prop_assert_eq!(
            coord.observe(req, wrong_resv, expires_at, now),
            ShortCircuit::ResultEvicted { reservation: resv }
        );
        prop_assert_eq!(
            coord.complete(req, resv, set_a),
            Err(DedupError::OutcomeConflict)
        );

        prop_assert_eq!(
            coord.observe(req, resv, expires_at, expires_at),
            ShortCircuit::Expired
        );
        prop_assert_eq!(coord.prune(expires_at), 1);
        prop_assert!(coord.is_empty());
    }

    #[test]
    fn coordinator_capacity_enforcement_and_expiry_prune_recovery(
        cap in 0usize..=6,
        now in 100u64..5_000,
    ) {
        let mut coord = RequestCoordinator::new(cap);
        let expired_req = id32(250);
        prop_assert_eq!(coord.observe(expired_req, id32(1), now, now), ShortCircuit::Expired);
        prop_assert!(coord.is_empty());

        for idx in 0..cap {
            let b = u8::try_from(idx).unwrap_or(0);
            let exp = now.saturating_add(u64::from(b).saturating_add(1).saturating_mul(10));
            let res = coord.observe(id32(b), id32(b.wrapping_add(100)), exp, now);
            prop_assert_eq!(res, ShortCircuit::NewWork { reservation: id32(b.wrapping_add(100)) });
        }
        prop_assert_eq!(coord.len(), cap);
        prop_assert_eq!(
            coord.in_flight_count() + coord.completed_count() + coord.evicted_count(),
            coord.len()
        );

        let extra = coord.observe(id32(200), id32(201), now.saturating_add(500), now);
        prop_assert_eq!(extra, ShortCircuit::LedgerFull);

        if cap >= 1 {
            let after_first_expiry = now.saturating_add(10);
            let admitted = coord.observe(
                id32(200),
                id32(201),
                after_first_expiry.saturating_add(500),
                after_first_expiry,
            );
            prop_assert_eq!(admitted, ShortCircuit::NewWork { reservation: id32(201) });
            prop_assert_eq!(coord.len(), cap);
        }
    }

    #[test]
    fn reauthorize_gates_every_responder_in_cached_results(
        peers in proptest::collection::vec(1u8..=16, 1..=8),
        revoked in 1u8..=16,
    ) {
        let mut set = ResultSet::new();
        for (idx, &p) in peers.iter().enumerate() {
            let rid = id32(u8::try_from(idx).unwrap_or(0));
            set.register(rid, id32(99), id32(p), vec![p]);
        }
        let revoked_key = id32(revoked);
        let contains_revoked = peers.contains(&revoked);

        let allowed = reauthorize(&set, |peer| *peer != revoked_key);
        prop_assert_eq!(allowed, !contains_revoked);

        let verdict = ShortCircuit::Cached { results: set.clone() }
            .reauthorized(|peer| *peer != revoked_key);
        if contains_revoked {
            prop_assert_eq!(verdict, ShortCircuit::ReauthorizationDenied);
        } else {
            prop_assert_eq!(verdict, ShortCircuit::Cached { results: set });
        }

        prop_assert_eq!(
            ShortCircuit::Expired.reauthorized(|_| false),
            ShortCircuit::Expired
        );
        prop_assert_eq!(
            ShortCircuit::LedgerFull.reauthorized(|_| false),
            ShortCircuit::LedgerFull
        );
    }
}
