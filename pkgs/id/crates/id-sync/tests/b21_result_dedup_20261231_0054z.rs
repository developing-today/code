//! Integration tests for `id_sync::federation::slices::b21_result_dedup`
//! (`ResultSet`, `RequestCoordinator`, and `reauthorize`, Refs #10210).

use id_sync::federation::slices::b21_result_dedup::{
    DedupError, PeerKey, Registration, RequestCoordinator, RequestId, ReservationId, ResultId,
    ResultSet, ShortCircuit, reauthorize,
};

fn key(byte: u8) -> PeerKey {
    [byte; 32]
}

fn req(byte: u8) -> RequestId {
    [byte; 32]
}

fn res_id(byte: u8) -> ResultId {
    [byte; 32]
}

fn rsv(byte: u8) -> ReservationId {
    [byte; 32]
}

fn body(byte: u8) -> [u8; 32] {
    [byte; 32]
}

#[test]
fn result_set_deduplicates_retains_provenance_rejects_conflicts_and_hashes_canonically() {
    let mut set_a = ResultSet::new();
    assert!(set_a.is_empty());
    assert_eq!(set_a.len(), 0);
    assert_eq!(set_a.total_provenance_count(), 0);

    // First registration is New.
    assert_eq!(
        set_a.register(res_id(2), body(0x20), key(1), b"proof-1".to_vec()),
        Registration::New
    );
    // Second responder for the same result_id and body_digest is Merged.
    assert_eq!(
        set_a.register(res_id(2), body(0x20), key(2), b"proof-2".to_vec()),
        Registration::Merged
    );
    // Conflicting body_digest under the same result_id is rejected without mutating provenance.
    assert_eq!(
        set_a.register(res_id(2), body(0x99), key(3), b"proof-bad".to_vec()),
        Registration::ConflictingBody
    );
    // Distinct result_id is New.
    assert_eq!(
        set_a.register(res_id(1), body(0x10), key(1), b"proof-a".to_vec()),
        Registration::New
    );

    assert_eq!(set_a.len(), 2);
    assert_eq!(set_a.total_provenance_count(), 3);
    if let Some(entry) = set_a.get(&res_id(2)) {
        assert_eq!(entry.body_digest, body(0x20));
        assert_eq!(entry.provenance_count(), 2);
        assert!(entry.has_responder(&key(1)));
        assert!(entry.has_responder(&key(2)));
        assert!(!entry.has_responder(&key(3)));
    } else {
        assert!(set_a.get(&res_id(2)).is_some());
    }

    // Insertion order does not change the canonical coherent-set digest.
    let mut set_b = ResultSet::new();
    assert_eq!(
        set_b.register(res_id(1), body(0x10), key(1), b"proof-a".to_vec()),
        Registration::New
    );
    assert_eq!(
        set_b.register(res_id(2), body(0x20), key(2), b"proof-2".to_vec()),
        Registration::New
    );
    assert_eq!(
        set_b.register(res_id(2), body(0x20), key(1), b"proof-1".to_vec()),
        Registration::Merged
    );
    assert_eq!(set_a.digest(), set_b.digest());

    // Reauthorization checks every responder across every entry.
    assert!(reauthorize(&set_a, |peer| *peer == key(1) || *peer == key(2)));
    assert!(!reauthorize(&set_a, |peer| *peer == key(1)));
}

#[test]
fn coordinator_short_circuits_in_flight_cached_evicted_expired_and_full_ledger() {
    let mut coord = RequestCoordinator::new(2);
    assert!(coord.is_empty());
    assert_eq!(coord.capacity(), 2);

    // Already-expired request is refused without inserting into the ledger.
    assert_eq!(
        coord.observe(req(9), rsv(9), 100, 100),
        ShortCircuit::Expired
    );
    assert!(coord.is_empty());

    // First observation creates NewWork; in-flight duplicate attaches with original reservation.
    let first = coord.observe(req(1), rsv(10), 500, 100);
    assert_eq!(
        first,
        ShortCircuit::NewWork {
            reservation: rsv(10)
        }
    );
    assert!(first.requires_execution());
    assert!(!first.is_short_circuited());
    assert_eq!(coord.in_flight_count(), 1);

    let dup = coord.observe(req(1), rsv(99), 500, 120);
    assert_eq!(
        dup,
        ShortCircuit::Attached {
            reservation: rsv(10),
            attachments: 1,
        }
    );
    assert!(!dup.requires_execution());
    assert!(dup.is_short_circuited());

    // Completion validates unknown work, reservation mismatch, idempotency, and outcome conflict.
    let mut set = ResultSet::new();
    set.register(res_id(1), body(0x11), key(1), b"p1".to_vec());
    assert_eq!(
        coord.complete(req(42), rsv(10), set.clone()),
        Err(DedupError::UnknownWork)
    );
    assert_eq!(
        coord.complete(req(1), rsv(99), set.clone()),
        Err(DedupError::ReservationMismatch)
    );
    assert_eq!(coord.complete(req(1), rsv(10), set.clone()), Ok(()));
    assert_eq!(coord.complete(req(1), rsv(10), set.clone()), Ok(()));
    let mut other_set = ResultSet::new();
    other_set.register(res_id(2), body(0x22), key(2), b"p2".to_vec());
    assert_eq!(
        coord.complete(req(1), rsv(10), other_set),
        Err(DedupError::OutcomeConflict)
    );
    assert_eq!(coord.completed_count(), 1);

    // Completed duplicate returns Cached and enforces reauthorization before release.
    let cached = coord.observe(req(1), rsv(88), 500, 200);
    assert!(cached.is_short_circuited());
    assert_eq!(
        cached.clone().reauthorized(|p| *p == key(1)),
        ShortCircuit::Cached {
            results: set.clone()
        }
    );
    assert_eq!(
        cached.reauthorized(|_| false),
        ShortCircuit::ReauthorizationDenied
    );

    // Evicting results while valid yields ResultEvicted (never reruns completed work).
    assert!(coord.evict_results(&req(1), 250));
    assert!(!coord.evict_results(&req(1), 250));
    assert_eq!(coord.evicted_count(), 1);
    assert_eq!(
        coord.observe(req(1), rsv(77), 500, 300),
        ShortCircuit::ResultEvicted {
            reservation: rsv(10)
        }
    );
    assert_eq!(
        coord.complete(req(1), rsv(10), set),
        Err(DedupError::OutcomeConflict)
    );

    // Fill capacity with a second live request; a third returns LedgerFull until expiry prunes.
    assert_eq!(
        coord.observe(req(2), rsv(20), 600, 300),
        ShortCircuit::NewWork {
            reservation: rsv(20)
        }
    );
    assert_eq!(coord.len(), 2);
    assert_eq!(
        coord.observe(req(3), rsv(30), 700, 300),
        ShortCircuit::LedgerFull
    );

    // At now=500, req(1) is expired so observe(req(3)) prunes req(1) and admits req(3).
    assert_eq!(
        coord.observe(req(1), rsv(10), 500, 500),
        ShortCircuit::Expired
    );
    assert_eq!(
        coord.observe(req(3), rsv(30), 700, 500),
        ShortCircuit::NewWork {
            reservation: rsv(30)
        }
    );
    assert_eq!(coord.prune(700), 2);
    assert!(coord.is_empty());
}
