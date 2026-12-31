//! Contract tests for `id_sync::federation::slices::b21_result_dedup` (#10210).

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, Registration, RequestCoordinator, ResultSet, ShortCircuit, reauthorize,
};

#[test]
fn result_set_merges_provenance_refuses_conflicts_and_hashes_canonically() {
    let mut set_a = ResultSet::new();
    let mut set_b = ResultSet::new();

    let id1 = [1u8; 32];
    let id2 = [2u8; 32];
    let body1 = [0xaa; 32];
    let body2 = [0xbb; 32];
    let peer1 = [0x11; 32];
    let peer2 = [0x22; 32];

    assert_eq!(
        set_a.register(id1, body1, peer1, b"proof-1".to_vec()),
        Registration::New
    );
    assert_eq!(
        set_a.register(id1, body1, peer2, b"proof-2".to_vec()),
        Registration::Merged
    );
    assert_eq!(
        set_a.register(id1, [0xff; 32], peer2, b"bad-body".to_vec()),
        Registration::ConflictingBody
    );
    assert_eq!(
        set_a.register(id2, body2, peer1, b"proof-3".to_vec()),
        Registration::New
    );

    // Registering in opposite order yields the exact same canonical digest.
    assert_eq!(
        set_b.register(id2, body2, peer1, b"proof-3".to_vec()),
        Registration::New
    );
    // First sight of id1 in set_b is New (production register: unseen id
    // inserts and returns New, b21_result_dedup.rs:192-203); the second
    // responder for the same id/body merges.
    assert_eq!(
        set_b.register(id1, body1, peer2, b"proof-2".to_vec()),
        Registration::New
    );
    assert_eq!(
        set_b.register(id1, body1, peer1, b"proof-1".to_vec()),
        Registration::Merged
    );

    assert_eq!(set_a.len(), 2);
    assert_eq!(set_a.total_provenance_count(), 3);
    assert_eq!(set_a.digest(), set_b.digest());

    let Some(entry1) = set_a.get(&id1) else {
        assert!(set_a.get(&id1).is_some(), "expected id1 in result set");
        return;
    };
    assert_eq!(entry1.body_digest, body1);
    assert_eq!(entry1.provenance_count(), 2);
    assert!(entry1.has_responder(&peer1));
    assert!(entry1.has_responder(&peer2));
    assert!(!entry1.canonical_bytes().is_empty());
}

#[test]
fn coordinator_short_circuits_reauthorizes_evicts_and_bounds_capacity() -> Result<(), DedupError> {
    let mut coord = RequestCoordinator::new(2);
    assert!(coord.is_empty());
    assert_eq!(coord.capacity(), 2);

    let req1 = [10u8; 32];
    let res1 = [20u8; 32];
    let peer_ok = [0x31; 32];
    let peer_revoked = [0x32; 32];

    // First sight creates NewWork; in-flight duplicates attach to the original reservation.
    assert_eq!(
        coord.observe(req1, res1, 100, 10),
        ShortCircuit::NewWork { reservation: res1 }
    );
    assert_eq!(
        coord.observe(req1, [99u8; 32], 100, 15),
        ShortCircuit::Attached {
            reservation: res1,
            attachments: 1,
        }
    );
    assert_eq!(coord.in_flight_count(), 1);

    // Build a coherent set with two responders.
    let mut results = ResultSet::new();
    results.register([1u8; 32], [2u8; 32], peer_ok, b"p-ok".to_vec());
    results.register([1u8; 32], [2u8; 32], peer_revoked, b"p-rev".to_vec());

    // Wrong reservation and unknown work are rejected.
    assert_eq!(
        coord.complete([88u8; 32], res1, results.clone()),
        Err(DedupError::UnknownWork)
    );
    assert_eq!(
        coord.complete(req1, [99u8; 32], results.clone()),
        Err(DedupError::ReservationMismatch)
    );

    // Completion is idempotent for identical results and conflicts on different results.
    coord.complete(req1, res1, results.clone())?;
    coord.complete(req1, res1, results.clone())?;
    assert_eq!(
        coord.complete(req1, res1, ResultSet::new()),
        Err(DedupError::OutcomeConflict)
    );
    assert_eq!(coord.completed_count(), 1);

    // Cached hit respects current responder policy via reauthorize / ShortCircuit::reauthorized.
    assert!(reauthorize(&results, |_| true));
    assert!(!reauthorize(&results, |peer| *peer != peer_revoked));
    let cached = coord.observe(req1, [77u8; 32], 100, 20);
    assert_eq!(
        cached.clone().reauthorized(|_| true),
        ShortCircuit::Cached {
            results: results.clone()
        }
    );
    assert_eq!(
        cached.reauthorized(|peer| *peer != peer_revoked),
        ShortCircuit::ReauthorizationDenied
    );

    // Evicting cached results preserves the ledger entry without allowing rerun.
    assert!(coord.evict_results(&req1, 25));
    assert_eq!(coord.evicted_count(), 1);
    assert_eq!(
        coord.observe(req1, [77u8; 32], 100, 30),
        ShortCircuit::ResultEvicted { reservation: res1 }
    );
    assert_eq!(
        coord.observe(req1, [77u8; 32], 100, 100),
        ShortCircuit::Expired
    );

    // Capacity bound refuses new work when full of unexpired items, then admits after expiry.
    let req2 = [11u8; 32];
    let req3 = [12u8; 32];
    assert_eq!(
        coord.observe(req2, [21u8; 32], 100, 30),
        ShortCircuit::NewWork {
            reservation: [21u8; 32]
        }
    );
    assert_eq!(
        coord.observe(req3, [22u8; 32], 150, 30),
        ShortCircuit::LedgerFull
    );

    // At now=100, req1 and req2 are expired so observe prunes them and admits req3.
    assert_eq!(
        coord.observe(req3, [22u8; 32], 150, 100),
        ShortCircuit::NewWork {
            reservation: [22u8; 32]
        }
    );
    assert_eq!(coord.len(), 1);

    Ok(())
}
