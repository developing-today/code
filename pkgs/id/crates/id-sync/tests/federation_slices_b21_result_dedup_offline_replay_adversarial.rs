#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_sync::federation::slices::b21_result_dedup`.
//!
//! Covers result-set provenance merging vs conflicting body rejection, canonical digest
//! insertion-order independence, in-flight attachment and reservation reuse, completed
//! outcome immutability, post-eviction no-rerun enforcement, expiry/capacity fail-closed
//! bounds, and cached-result reauthorization denial on responder revocation.

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};

fn make_single_result_set(
    result_id: ResultId,
    body_digest: [u8; 32],
    responder: PeerKey,
    proof: Vec<u8>,
) -> ResultSet {
    let mut set = ResultSet::new();
    assert_eq!(
        set.register(result_id, body_digest, responder, proof),
        Registration::New
    );
    set
}

#[test]
fn offline_replay_result_set_merges_provenance_and_rejects_conflicting_body_digest() {
    let mut set = ResultSet::new();
    let rid: ResultId = [0x11u8; 32];
    let body_a = [0xAAu8; 32];
    let body_b = [0xBBu8; 32];
    let peer_1: PeerKey = [0x01u8; 32];
    let peer_2: PeerKey = [0x02u8; 32];
    let peer_3: PeerKey = [0x03u8; 32];

    assert_eq!(
        set.register(rid, body_a, peer_1, vec![1, 2]),
        Registration::New
    );
    // Same body from another responder merges provenance without replacing first.
    assert_eq!(
        set.register(rid, body_a, peer_2, vec![3, 4]),
        Registration::Merged
    );
    // Duplicate responder proof keeps original proof (or_insert semantics).
    assert_eq!(
        set.register(rid, body_a, peer_1, vec![9, 9]),
        Registration::Merged
    );
    // Conflicting body digest for the same ResultId is rejected; first body stands.
    assert_eq!(
        set.register(rid, body_b, peer_3, vec![5, 6]),
        Registration::ConflictingBody
    );

    let entry = set.get(&rid).unwrap();
    assert_eq!(entry.body_digest, body_a);
    assert_eq!(entry.provenance_count(), 2);
    assert!(entry.has_responder(&peer_1));
    assert!(entry.has_responder(&peer_2));
    assert!(!entry.has_responder(&peer_3));
    assert_eq!(entry.provenance.get(&peer_1), Some(&vec![1, 2]));
    assert_eq!(set.len(), 1);
    assert_eq!(set.total_provenance_count(), 2);
}

#[test]
fn offline_replay_result_set_canonical_bytes_and_digest_are_insertion_order_independent() {
    let r1: ResultId = [0x10u8; 32];
    let r2: ResultId = [0x20u8; 32];
    let b1 = [0xA1u8; 32];
    let b2 = [0xB2u8; 32];
    let p1: PeerKey = [0x01u8; 32];
    let p2: PeerKey = [0x02u8; 32];

    let mut set_a = ResultSet::new();
    set_a.register(r1, b1, p1, vec![1]);
    set_a.register(r1, b1, p2, vec![2]);
    set_a.register(r2, b2, p2, vec![3]);

    let mut set_b = ResultSet::new();
    set_b.register(r2, b2, p2, vec![3]);
    set_b.register(r1, b1, p2, vec![2]);
    set_b.register(r1, b1, p1, vec![1]);

    assert_eq!(set_a.digest(), set_b.digest());
    assert_eq!(
        set_a.get(&r1).unwrap().canonical_bytes(),
        set_b.get(&r1).unwrap().canonical_bytes()
    );
}

#[test]
fn offline_replay_coordinator_attaches_in_flight_and_reuses_original_reservation() {
    let mut coord = RequestCoordinator::new(4);
    let req: RequestId = [0x31u8; 32];
    let orig_resv: ReservationId = [0x41u8; 32];
    let caller_resv: ReservationId = [0x99u8; 32];

    let v1 = coord.observe(req, orig_resv, 100, 10);
    assert_eq!(
        v1,
        ShortCircuit::NewWork {
            reservation: orig_resv
        }
    );
    assert!(v1.requires_execution());
    assert!(!v1.is_short_circuited());

    // Duplicate in-flight arrival attaches to original reservation, never minting caller_resv.
    let v2 = coord.observe(req, caller_resv, 200, 15);
    assert_eq!(
        v2,
        ShortCircuit::Attached {
            reservation: orig_resv,
            attachments: 1,
        }
    );
    assert!(!v2.requires_execution());
    assert!(v2.is_short_circuited());

    let v3 = coord.observe(req, caller_resv, 200, 20);
    assert_eq!(
        v3,
        ShortCircuit::Attached {
            reservation: orig_resv,
            attachments: 2,
        }
    );
}

#[test]
fn offline_replay_completed_outcome_immutability_and_reservation_mismatch_rejection() {
    let mut coord = RequestCoordinator::new(4);
    let req: RequestId = [0x51u8; 32];
    let unknown_req: RequestId = [0x52u8; 32];
    let resv: ReservationId = [0x61u8; 32];
    let wrong_resv: ReservationId = [0x62u8; 32];

    let results_a = make_single_result_set([0x01u8; 32], [0xAAu8; 32], [0x09u8; 32], vec![1]);
    let results_b = make_single_result_set([0x01u8; 32], [0xBBu8; 32], [0x09u8; 32], vec![2]);

    assert_eq!(
        coord.complete(unknown_req, resv, results_a.clone()),
        Err(DedupError::UnknownWork)
    );

    assert_eq!(
        coord.observe(req, resv, 100, 10),
        ShortCircuit::NewWork { reservation: resv }
    );
    assert_eq!(
        coord.complete(req, wrong_resv, results_a.clone()),
        Err(DedupError::ReservationMismatch)
    );
    assert_eq!(coord.complete(req, resv, results_a.clone()), Ok(()));
    // Identical completion is idempotent; conflicting result set is rejected.
    assert_eq!(coord.complete(req, resv, results_a.clone()), Ok(()));
    assert_eq!(
        coord.complete(req, resv, results_b),
        Err(DedupError::OutcomeConflict)
    );
    assert_eq!(
        coord.observe(req, wrong_resv, 100, 50),
        ShortCircuit::Cached { results: results_a }
    );
}

#[test]
fn offline_replay_evicted_results_never_rerun_and_block_late_completion() {
    let mut coord = RequestCoordinator::new(4);
    let req: RequestId = [0x71u8; 32];
    let resv: ReservationId = [0x72u8; 32];
    let results = make_single_result_set([0x05u8; 32], [0xCCu8; 32], [0x0Au8; 32], vec![7]);

    assert_eq!(
        coord.observe(req, resv, 100, 10),
        ShortCircuit::NewWork { reservation: resv }
    );
    // Cannot evict while still in-flight.
    assert!(!coord.evict_results(&req, 15));

    assert_eq!(coord.complete(req, resv, results.clone()), Ok(()));
    // Evicting at or after expiry fails.
    assert!(!coord.evict_results(&req, 100));
    // Evicting while live succeeds and preserves ledger entry.
    assert!(coord.evict_results(&req, 50));
    assert_eq!(coord.evicted_count(), 1);
    assert_eq!(coord.completed_count(), 0);

    // Subsequent replay before expiry reports ResultEvicted under same reservation (never NewWork).
    assert_eq!(
        coord.observe(req, [0xFFu8; 32], 100, 60),
        ShortCircuit::ResultEvicted { reservation: resv }
    );
    // Late completion against evicted entry returns OutcomeConflict.
    assert_eq!(
        coord.complete(req, resv, results),
        Err(DedupError::OutcomeConflict)
    );
    // At exact expiry boundary now == expires_at, verdict becomes Expired.
    assert_eq!(
        coord.observe(req, [0xFFu8; 32], 100, 100),
        ShortCircuit::Expired
    );
}

#[test]
fn offline_replay_expiry_boundary_and_capacity_fail_closed_with_auto_prune() {
    let mut coord = RequestCoordinator::new(2);
    let r1: RequestId = [0x81u8; 32];
    let r2: RequestId = [0x82u8; 32];
    let r3: RequestId = [0x83u8; 32];
    let stale: RequestId = [0x84u8; 32];

    // Pre-expired fresh request is rejected without consuming capacity.
    assert_eq!(
        coord.observe(stale, [0x01u8; 32], 50, 50),
        ShortCircuit::Expired
    );
    assert!(coord.is_empty());

    assert_eq!(
        coord.observe(r1, [0x11u8; 32], 50, 10),
        ShortCircuit::NewWork {
            reservation: [0x11u8; 32]
        }
    );
    assert_eq!(
        coord.observe(r2, [0x22u8; 32], 100, 10),
        ShortCircuit::NewWork {
            reservation: [0x22u8; 32]
        }
    );
    assert_eq!(
        coord.observe(r3, [0x33u8; 32], 200, 49),
        ShortCircuit::LedgerFull
    );
    assert_eq!(coord.len(), 2);

    // At now == 50, r1 is expired and auto-pruned during observe(r3), allowing r3.
    assert_eq!(
        coord.observe(r3, [0x33u8; 32], 200, 50),
        ShortCircuit::NewWork {
            reservation: [0x33u8; 32]
        }
    );
    assert_eq!(coord.len(), 2);
}

#[test]
fn offline_replay_reauthorize_denies_cached_disclosure_when_any_responder_revoked() {
    let good_peer: PeerKey = [0x11u8; 32];
    let revoked_peer: PeerKey = [0x22u8; 32];
    let mut results = ResultSet::new();
    results.register([0x01u8; 32], [0xAAu8; 32], good_peer, vec![1]);
    results.register([0x01u8; 32], [0xAAu8; 32], revoked_peer, vec![2]);

    assert!(reauthorize(&results, |_| true));
    assert!(!reauthorize(&results, |p| *p != revoked_peer));

    let cached = ShortCircuit::Cached {
        results: results.clone(),
    };
    assert_eq!(
        cached.clone().reauthorized(|p| *p != revoked_peer),
        ShortCircuit::ReauthorizationDenied
    );
    assert_eq!(
        cached.reauthorized(|_| true),
        ShortCircuit::Cached { results }
    );

    // Non-cached variants pass through reauthorized() unchanged.
    assert_eq!(
        ShortCircuit::Expired.reauthorized(|_| false),
        ShortCircuit::Expired
    );
    assert_eq!(
        ShortCircuit::LedgerFull.reauthorized(|_| false),
        ShortCircuit::LedgerFull
    );
}
