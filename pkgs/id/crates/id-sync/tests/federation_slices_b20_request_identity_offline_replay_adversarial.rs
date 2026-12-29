#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Offline-replay adversarial tests for `id_sync::federation::slices::b20_request_identity`.
//!
//! Covers binding tampering, origin-nonce replay persistence across grace windows,
//! duplicate in-flight and completed outcome immutability, expiry boundary tombstoning,
//! grant-chain cycle rejection, capacity fail-closed behavior, and saturating grace arithmetic.
//!
//! ABI boundary note (Refs #20792, #20785): Host-side Rust adversarial tests
//! for `id_sync::federation::slices::b20_request_identity` (`DedupLedger`,
//! `RequestIdentity`, `QueryBinding`, `Classification`, `DedupError`).
//! Exposes no `extern "C"` FFI symbols or Wasm32 guest ABI shims; operates
//! strictly above `pkgs/id/examples/roc-world/ABI.md` and
//! `pkgs/id/examples/roc-world/platform.roc`.

use id_sync::federation::slices::b20_request_identity::{
    Classification, DedupError, DedupLedger, DedupLedgerSnapshot, OutcomeId, PeerKey, QueryBinding,
    RequestId, RequestIdentity,
};

fn base_binding(issued_at: u64, expires_at: u64) -> QueryBinding {
    QueryBinding {
        query_digest: [0x11u8; 32],
        scope: b"scope:federation/read".to_vec(),
        issued_at,
        expires_at,
        initial_max_hops: 4,
    }
}

fn identity(origin_byte: u8, nonce_byte: u8, binding: QueryBinding) -> RequestIdentity {
    RequestIdentity::new([origin_byte; 32], [nonce_byte; 32], binding)
}

#[test]
fn offline_replay_tampered_binding_fields_never_collide_and_fail_binding_check() {
    let mut ledger = DedupLedger::new(8, 30);
    let orig = identity(0xA1, 0x01, base_binding(10, 100));
    assert!(orig.binding_is_valid());
    assert_eq!(ledger.observe(&orig, 20), Classification::New);

    let mut tampered_digest = orig.clone();
    tampered_digest.binding.query_digest[0] ^= 0xFF;
    assert!(!tampered_digest.binding_is_valid());
    assert_eq!(
        ledger.observe(&tampered_digest, 20),
        Classification::BindingConflict
    );
    assert_eq!(
        ledger.complete(&tampered_digest, [0x77u8; 32]),
        Err(DedupError::InvalidIdentity)
    );

    let mut tampered_scope = orig.clone();
    tampered_scope.binding.scope.push(b'!');
    assert!(!tampered_scope.binding_is_valid());
    assert_eq!(
        ledger.observe(&tampered_scope, 20),
        Classification::BindingConflict
    );

    let mut tampered_issued = orig.clone();
    tampered_issued.binding.issued_at = 11;
    assert!(!tampered_issued.binding_is_valid());
    assert_eq!(
        ledger.observe(&tampered_issued, 20),
        Classification::BindingConflict
    );

    let mut tampered_expires = orig.clone();
    tampered_expires.binding.expires_at = 999;
    assert!(!tampered_expires.binding_is_valid());
    assert_eq!(
        ledger.observe(&tampered_expires, 20),
        Classification::BindingConflict
    );

    let mut tampered_hops = orig.clone();
    tampered_hops.binding.initial_max_hops = 5;
    assert!(!tampered_hops.binding_is_valid());
    assert_eq!(
        ledger.observe(&tampered_hops, 20),
        Classification::BindingConflict
    );

    // Original in-flight entry remains untouched.
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger.observe(&orig, 25), Classification::DuplicateInFlight);
}

#[test]
fn offline_replay_same_origin_and_nonce_with_different_binding_is_rejected_as_replay() {
    let mut ledger = DedupLedger::new(8, 25);
    let first = identity(0xB2, 0x09, base_binding(10, 100));
    let mut alt_binding = base_binding(10, 100);
    alt_binding.query_digest = [0x22u8; 32];
    let replayed = identity(0xB2, 0x09, alt_binding);

    assert!(replayed.binding_is_valid());
    assert_ne!(first.id, replayed.id);

    assert_eq!(ledger.observe(&first, 20), Classification::New);
    assert_eq!(ledger.observe(&replayed, 25), Classification::Replay);
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger.nonce_len(), 1);

    // Transition first entry to tombstone at expiry; replay must still be blocked during grace window.
    assert_eq!(ledger.observe(&first, 100), Classification::Expired);
    let mut later_binding = base_binding(10, 200);
    later_binding.scope = b"scope:escalated".to_vec();
    let replayed_in_grace = identity(0xB2, 0x09, later_binding);
    assert_eq!(
        ledger.observe(&replayed_in_grace, 124),
        Classification::Replay
    );

    // After expires_at + cleanup_grace_secs (100 + 25 = 125), pruning frees the nonce mapping.
    assert_eq!(ledger.prune(124), 0);
    assert_eq!(ledger.prune(125), 1);
    assert_eq!(ledger.len(), 0);
    assert_eq!(ledger.nonce_len(), 0);
    assert_eq!(ledger.observe(&replayed_in_grace, 125), Classification::New);
}

#[test]
fn offline_replay_duplicate_in_flight_and_completed_outcome_immutability() {
    let mut ledger = DedupLedger::new(4, 15);
    let req = identity(0xC3, 0x01, base_binding(0, 100));
    let unknown = identity(0xC3, 0x02, base_binding(0, 100));
    let outcome_a: OutcomeId = [0xAAu8; 32];
    let outcome_b: OutcomeId = [0xBBu8; 32];

    assert_eq!(
        ledger.complete(&unknown, outcome_a),
        Err(DedupError::UnknownRequest)
    );
    assert_eq!(ledger.cached_outcome(&req.id), None);

    assert_eq!(ledger.observe(&req, 10), Classification::New);
    assert_eq!(ledger.observe(&req, 15), Classification::DuplicateInFlight);
    assert_eq!(ledger.cached_outcome(&req.id), None);

    assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
    assert_eq!(ledger.complete(&req, outcome_a), Ok(()));
    assert_eq!(
        ledger.complete(&req, outcome_b),
        Err(DedupError::OutcomeConflict)
    );
    assert_eq!(ledger.cached_outcome(&req.id), Some(outcome_a));
    assert_eq!(ledger.observe(&req, 99), Classification::DuplicateCompleted);
}

#[test]
fn offline_replay_expiry_boundary_tombstone_prevents_rerun_and_late_completion() {
    let mut ledger = DedupLedger::new(4, 20);
    let req = identity(0xD4, 0x01, base_binding(10, 50));
    let outcome: OutcomeId = [0x44u8; 32];

    assert_eq!(ledger.observe(&req, 10), Classification::New);
    assert_eq!(ledger.complete(&req, outcome), Ok(()));
    assert_eq!(ledger.cached_outcome(&req.id), Some(outcome));

    // Exact expiry boundary now == expires_at transitions to tombstone and clears cached outcome.
    assert_eq!(ledger.observe(&req, 50), Classification::Expired);
    assert_eq!(ledger.cached_outcome(&req.id), None);
    assert_eq!(
        ledger.complete(&req, outcome),
        Err(DedupError::OutcomeConflict)
    );

    // Even if a peer replays with a skewed earlier clock, tombstoned entry stays Expired.
    assert_eq!(ledger.observe(&req, 49), Classification::Expired);

    // A fresh request that is already expired at arrival is rejected without occupying capacity.
    let stale = identity(0xD4, 0x02, base_binding(10, 50));
    assert_eq!(ledger.observe(&stale, 50), Classification::Expired);
    assert_eq!(ledger.len(), 1);
    assert_eq!(ledger.nonce_len(), 1);
}

#[test]
fn offline_replay_cycle_detection_precedes_registration_and_respects_expiry_and_binding() {
    let mut ledger = DedupLedger::new(4, 20);
    let local_peer: PeerKey = [0xEEu8; 32];
    let other_peer: PeerKey = [0x12u8; 32];
    let req = identity(0xE5, 0x01, base_binding(10, 100));

    // Live request with local_peer in path returns Cycle without mutating ledger.
    assert_eq!(
        ledger.observe_with_path(&req, &[other_peer, local_peer], &local_peer, 20),
        Classification::Cycle
    );
    assert_eq!(ledger.len(), 0);
    assert_eq!(ledger.nonce_len(), 0);

    // Invalid binding takes precedence over cycle detection.
    let mut invalid = req.clone();
    invalid.binding.initial_max_hops = 99;
    assert_eq!(
        ledger.observe_with_path(&invalid, &[local_peer], &local_peer, 20),
        Classification::BindingConflict
    );

    // Expired request with local_peer in path classifies as Expired rather than Cycle.
    assert_eq!(
        ledger.observe_with_path(&req, &[local_peer], &local_peer, 100),
        Classification::Expired
    );

    // Non-cyclic path registers normally.
    assert_eq!(
        ledger.observe_with_path(&req, &[other_peer], &local_peer, 20),
        Classification::New
    );
    assert_eq!(ledger.len(), 1);
}

#[test]
fn offline_replay_capacity_exhaustion_fails_closed_and_grace_overflow_is_safe() {
    let mut ledger = DedupLedger::new(2, 20);
    let req1 = identity(0xF1, 0x01, base_binding(0, 50));
    let req2 = identity(0xF1, 0x02, base_binding(0, 100));
    let req3 = identity(0xF1, 0x03, base_binding(0, 200));

    assert_eq!(ledger.observe(&req1, 10), Classification::New);
    assert_eq!(ledger.observe(&req2, 10), Classification::New);
    assert_eq!(ledger.observe(&req3, 69), Classification::LedgerFull);
    assert_eq!(ledger.len(), 2);

    // At now == 70 (req1 expires_at 50 + grace 20), observe prunes req1 and admits req3.
    assert_eq!(ledger.observe(&req3, 70), Classification::New);
    assert_eq!(ledger.len(), 2);

    // Saturating addition guards against u64 wrap-around on extreme expiry + grace.
    let mut overflow_ledger = DedupLedger::new(2, 100);
    let far_future = identity(0xF2, 0x01, base_binding(0, u64::MAX - 5));
    assert_eq!(
        overflow_ledger.observe(&far_future, 1_000),
        Classification::New
    );
    assert_eq!(overflow_ledger.prunable_count(1_000), 0);
    assert_eq!(overflow_ledger.prune(1_000), 0);
    assert_eq!(overflow_ledger.len(), 1);
}

#[test]
fn offline_replay_query_binding_canonical_bytes_domain_separation_and_snapshot_accuracy() {
    let b1 = QueryBinding {
        query_digest: [0x33u8; 32],
        scope: b"ab".to_vec(),
        issued_at: 10,
        expires_at: 60,
        initial_max_hops: 2,
    };
    let b2 = QueryBinding {
        query_digest: [0x33u8; 32],
        scope: b"abc".to_vec(),
        issued_at: 10,
        expires_at: 60,
        initial_max_hops: 2,
    };
    assert_eq!(b1.canonical_bytes(), b1.canonical_bytes());
    assert_ne!(b1.digest(), b2.digest());
    assert_ne!(
        RequestId::derive(&[0x01u8; 32], &[0x02u8; 32], &b1),
        RequestId::derive(&[0x01u8; 32], &[0x02u8; 32], &b2)
    );

    let mut ledger = DedupLedger::new(4, 10);
    let r1 = identity(0x01, 0x01, b1);
    let r2 = identity(0x01, 0x02, b2);
    assert_eq!(ledger.observe(&r1, 20), Classification::New);
    assert_eq!(ledger.observe(&r2, 20), Classification::New);
    assert_eq!(ledger.complete(&r1, [0x55u8; 32]), Ok(()));
    assert_eq!(ledger.observe(&r2, 60), Classification::Expired);

    assert_eq!(
        ledger.snapshot_at(70),
        DedupLedgerSnapshot {
            capacity: 4,
            total_entries: 2,
            nonce_entries: 2,
            in_flight: 0,
            completed: 1,
            tombstones: 1,
            prunable_at: 2,
            remaining_capacity: 2,
            utilization_bps: 5_000,
        }
    );
}
