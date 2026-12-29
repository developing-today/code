#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Spec-derived table tests for `id_core::lease`.
//!
//! Covers `LeasePolicy`, `LeaseTable` grant/renew/cancel/reap/check_fence,
//! `WireLease::anchor` / `HeldLease` liveness math, and `LeaseError` variants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::lease::{CancelOutcome, LeaseDomain, LeaseError, LeaseId, LeasePolicy, LeaseTable};

const SCOPE_A: [u8; 32] = [7u8; 32];
const SCOPE_B: [u8; 32] = [9u8; 32];

fn exclusive_policy() -> LeasePolicy {
    LeasePolicy {
        max_ttl_ms: 10_000,
        max_renew_ttl_ms: 5_000,
        renewable: true,
        exclusive: true,
    }
}

#[test]
fn grant_validation_and_policy_clamping_table() {
    let mut table = LeaseTable::new();

    // Missing domain policy fails closed.
    assert_eq!(
        table.grant(LeaseDomain::WriteEpoch, "alice", SCOPE_A, 1_000, 100),
        Err(LeaseError::NoPolicy(LeaseDomain::WriteEpoch))
    );

    table.set_policy(LeaseDomain::WriteEpoch, exclusive_policy());

    // Empty / whitespace holder and zero duration are rejected.
    assert_eq!(
        table.grant(LeaseDomain::WriteEpoch, "   ", SCOPE_A, 1_000, 100),
        Err(LeaseError::InvalidHolder)
    );
    assert_eq!(
        table.grant(LeaseDomain::WriteEpoch, "alice", SCOPE_A, 0, 100),
        Err(LeaseError::ZeroDuration)
    );

    // Desired TTL above max_ttl_ms is clamped to max_ttl_ms.
    let lease = table
        .grant(LeaseDomain::WriteEpoch, "alice", SCOPE_A, 99_999, 100)
        .expect("grant lease");
    assert_eq!(lease.granted_ttl_ms, 10_000);
    assert_eq!(lease.epoch, 1);

    // Exclusive domain refuses a second live holder on the same scope.
    assert_eq!(
        table.grant(LeaseDomain::WriteEpoch, "bob", SCOPE_A, 1_000, 500),
        Err(LeaseError::Conflict(lease.id))
    );

    // Different scope is unaffected.
    let other = table
        .grant(LeaseDomain::WriteEpoch, "bob", SCOPE_B, 2_000, 500)
        .expect("grant other scope");
    assert_eq!(other.granted_ttl_ms, 2_000);
    assert_eq!(other.epoch, 1);
}

#[test]
fn held_lease_anchor_liveness_and_remaining_table() {
    let mut table = LeaseTable::new();
    table.set_policy(LeaseDomain::WorldSession, exclusive_policy());

    let wire = table
        .grant(LeaseDomain::WorldSession, "alice", SCOPE_A, 5_000, 1_000)
        .expect("grant");
    // Anchored at 1_000 with 500ms safety margin -> deadline at 5_500.
    let held = wire.anchor(1_000, 500);
    assert_eq!(held.deadline_ms, 5_500);

    let cases = [
        (1_000u64, true, 4_500u64),
        (5_499, true, 1),
        (5_500, false, 0),
        (9_000, false, 0),
    ];
    for (now, live, rem) in cases {
        assert_eq!(held.is_live(now), live, "now={now}");
        assert_eq!(held.remaining_ms(now), rem, "now={now}");
    }
}

#[test]
fn renew_cancel_reap_and_fencing_epoch_lifecycle() {
    let mut table = LeaseTable::new();
    table.set_policy(LeaseDomain::WriteEpoch, exclusive_policy());

    let l1 = table
        .grant(LeaseDomain::WriteEpoch, "alice", SCOPE_A, 4_000, 1_000)
        .expect("grant l1");
    assert!(table.is_live(l1.id, 4_999));
    assert!(!table.is_live(l1.id, 5_000));
    assert!(
        table
            .check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, l1.epoch, 2_000)
            .is_ok()
    );

    // Wrong holder cannot renew or cancel.
    assert_eq!(
        table.renew(l1.id, "bob", 2_000, 2_000),
        Err(LeaseError::WrongHolder(l1.id))
    );
    assert_eq!(
        table.cancel(l1.id, "bob"),
        Err(LeaseError::WrongHolder(l1.id))
    );

    // Valid renewal clamps to max_renew_ttl_ms (5_000) and keeps the same epoch.
    let renewed = table
        .renew(l1.id, "alice", 20_000, 2_000)
        .expect("renew l1");
    assert_eq!(renewed.granted_ttl_ms, 5_000);
    assert_eq!(renewed.epoch, l1.epoch);
    assert!(table.is_live(l1.id, 6_999));
    assert!(!table.is_live(l1.id, 7_000));

    // Reap after expiry removes l1.
    let reaped = table.reap(7_000);
    assert_eq!(reaped, vec![l1.id]);
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, l1.epoch, 7_000),
        Err(LeaseError::NotLeased)
    );

    // Next grant advances epoch to 2; old epoch 1 fails with StaleEpoch.
    let l2 = table
        .grant(LeaseDomain::WriteEpoch, "bob", SCOPE_A, 3_000, 7_500)
        .expect("grant l2");
    assert_eq!(l2.epoch, 2);
    assert_eq!(
        table.check_fence(LeaseDomain::WriteEpoch, &SCOPE_A, 1, 8_000),
        Err(LeaseError::StaleEpoch {
            presented: 1,
            current: 2,
        })
    );

    // Cancel is idempotent for the holder and unknown IDs return AlreadyGone.
    assert_eq!(table.cancel(l2.id, "bob"), Ok(CancelOutcome::Cancelled));
    assert_eq!(table.cancel(l2.id, "bob"), Ok(CancelOutcome::AlreadyGone));
    assert_eq!(
        table.cancel(LeaseId(999_999), "bob"),
        Ok(CancelOutcome::AlreadyGone)
    );
}
