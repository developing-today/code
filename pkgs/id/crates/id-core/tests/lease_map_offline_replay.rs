//! Defensive offline-replay verification tests for `id_core::lease_map`.
//!
//! Threat model (Refs #21470):
//! - Replaying a stale or equal epoch must be fenced both while the lease is
//!   active and after `remove` or `reap_expired`.
//! - Cancelled leases must never renew in subsequent `renew_all` batches and
//!   must not expose an active expiry.
//! - Exact expiry boundaries (`now == expires_at`) must fail closed, mixed
//!   batches must remain deterministic in ascending key order, and saturating
//!   arithmetic must prevent wrap-around renewal attacks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_core::lease_map::{LeaseMap, RenewFailure, RenewOutcome};

#[test]
fn stale_and_equal_epoch_replay_fenced_before_and_after_remove() {
    let mut map = LeaseMap::new();
    assert!(map.register(10, 500, 5).is_ok());

    // Equal and lower epochs fail without altering active expiry.
    assert_eq!(
        map.register(10, 999, 5),
        Err(RenewFailure::Fenced {
            entry_epoch: 5,
            current_epoch: 5,
        })
    );
    assert_eq!(
        map.register(10, 999, 1),
        Err(RenewFailure::Fenced {
            entry_epoch: 1,
            current_epoch: 5,
        })
    );
    assert_eq!(map.expires_at(10), Some(500));

    // After remove, high-water fencing still blocks epoch <= 5.
    assert!(map.remove(10));
    assert_eq!(map.expires_at(10), None);
    assert_eq!(
        map.register(10, 999, 5),
        Err(RenewFailure::Fenced {
            entry_epoch: 5,
            current_epoch: 5,
        })
    );
    assert_eq!(
        map.register(10, 999, 4),
        Err(RenewFailure::Fenced {
            entry_epoch: 4,
            current_epoch: 5,
        })
    );

    // Strictly higher epoch succeeds.
    assert!(map.register(10, 800, 6).is_ok());
    assert_eq!(map.expires_at(10), Some(800));
}

#[test]
fn reap_expired_preserves_epoch_high_water_against_replayed_generation() {
    let mut map = LeaseMap::new();
    assert!(map.register(21, 100, 3).is_ok());
    assert!(map.register(22, 400, 1).is_ok());

    let dropped = map.reap_expired(100);
    assert_eq!(dropped, vec![21]);
    assert_eq!(map.len(), 1);
    assert_eq!(map.expires_at(21), None);
    assert_eq!(map.expires_at(22), Some(400));

    // Replaying the reaped lease's epoch (3) or lower must still be fenced.
    assert_eq!(
        map.register(21, 600, 3),
        Err(RenewFailure::Fenced {
            entry_epoch: 3,
            current_epoch: 3,
        })
    );
    assert_eq!(
        map.register(21, 600, 2),
        Err(RenewFailure::Fenced {
            entry_epoch: 2,
            current_epoch: 3,
        })
    );

    // Next generation registers cleanly.
    assert!(map.register(21, 600, 4).is_ok());
    assert_eq!(map.expires_at(21), Some(600));
}

#[test]
fn cancelled_lease_cannot_renew_across_repeated_batches() {
    let mut map = LeaseMap::new();
    assert!(map.register(30, 500, 1).is_ok());
    assert!(map.cancel(30));
    assert_eq!(map.expires_at(30), None);
    assert_eq!(map.len(), 1);

    for now in [10, 100, 499, 500, 900] {
        assert_eq!(
            map.renew_all(now, 250),
            vec![(30, RenewOutcome::Failed(RenewFailure::Cancelled))]
        );
        assert_eq!(map.expires_at(30), None);
    }

    // Reaping at or after original expiry drops the cancelled tombstone.
    assert_eq!(map.reap_expired(500), vec![30]);
    assert!(map.is_empty());
    // Epoch 1 remains spent even after reaping the cancelled entry.
    assert_eq!(
        map.register(30, 1_000, 1),
        Err(RenewFailure::Fenced {
            entry_epoch: 1,
            current_epoch: 1,
        })
    );
}

#[test]
fn exact_expiry_boundary_fails_closed_at_now_equals_expires_at() {
    let mut map = LeaseMap::new();
    assert!(map.register(40, 200, 1).is_ok());

    // One tick before expiry succeeds.
    assert_eq!(
        map.renew_all(199, 101),
        vec![(40, RenewOutcome::Renewed { expires_at: 300 })]
    );
    assert_eq!(map.expires_at(40), Some(300));

    // At exact expiry tick, renewal fails closed and keeps prior expiry.
    assert_eq!(
        map.renew_all(300, 100),
        vec![(40, RenewOutcome::Failed(RenewFailure::Expired))]
    );
    assert_eq!(map.expires_at(40), Some(300));
}

#[test]
fn mixed_batch_renew_all_is_deterministic_key_ordered_and_isolated() {
    let mut map = LeaseMap::new();
    assert!(map.register(50, 300, 1).is_ok());
    assert!(map.register(10, 100, 1).is_ok());
    assert!(map.register(30, 500, 1).is_ok());
    assert!(map.register(20, 400, 2).is_ok());
    assert!(map.cancel(30));

    let outcomes = map.renew_all(200, 75);
    assert_eq!(
        outcomes,
        vec![
            (10, RenewOutcome::Failed(RenewFailure::Expired)),
            (20, RenewOutcome::Renewed { expires_at: 275 }),
            (30, RenewOutcome::Failed(RenewFailure::Cancelled)),
            (50, RenewOutcome::Renewed { expires_at: 275 }),
        ]
    );

    assert_eq!(map.expires_at(10), Some(100));
    assert_eq!(map.expires_at(20), Some(275));
    assert_eq!(map.expires_at(30), None);
    assert_eq!(map.expires_at(50), Some(275));
}

#[test]
fn zero_duration_renewal_and_u64_max_saturation_never_overflow() {
    let mut map = LeaseMap::new();
    assert!(map.register(60, 100, 1).is_ok());
    assert!(map.register(61, u64::MAX - 2, u64::MAX).is_ok());

    // Zero duration sets expiry to `now`, which is expired on the next check at `now`.
    let out1 = map.renew_all(50, 0);
    assert_eq!(
        out1,
        vec![
            (60, RenewOutcome::Renewed { expires_at: 50 }),
            (61, RenewOutcome::Renewed { expires_at: 50 }),
        ]
    );
    let out2 = map.renew_all(50, 100);
    assert_eq!(
        out2,
        vec![
            (60, RenewOutcome::Failed(RenewFailure::Expired)),
            (61, RenewOutcome::Failed(RenewFailure::Expired)),
        ]
    );

    // Saturating addition near u64::MAX never wraps around.
    assert!(map.register(62, u64::MAX - 1, 1).is_ok());
    let out3 = map.renew_all(u64::MAX - 5, 1_000);
    assert_eq!(
        out3,
        vec![
            (60, RenewOutcome::Failed(RenewFailure::Expired)),
            (61, RenewOutcome::Failed(RenewFailure::Expired)),
            (
                62,
                RenewOutcome::Renewed {
                    expires_at: u64::MAX
                }
            ),
        ]
    );

    // Key 61 at epoch u64::MAX permanently fences any further registration.
    assert_eq!(
        map.register(61, u64::MAX, u64::MAX),
        Err(RenewFailure::Fenced {
            entry_epoch: u64::MAX,
            current_epoch: u64::MAX,
        })
    );
}

#[test]
fn cancel_and_remove_on_unknown_keys_are_idempotent_noops() {
    let mut map = LeaseMap::new();
    assert!(map.is_empty());
    assert!(!map.cancel(999));
    assert!(!map.remove(999));
    assert_eq!(map.len(), 0);
    assert_eq!(map.renew_all(0, 100), Vec::new());
    assert!(map.reap_expired(u64::MAX).is_empty());

    // Unknown key has no high-water mark yet, so epoch 0 or 1 can register.
    assert!(map.register(999, 50, 1).is_ok());
    assert_eq!(map.len(), 1);
    assert!(map.remove(999));
    assert!(!map.remove(999));
    assert!(map.is_empty());
}
