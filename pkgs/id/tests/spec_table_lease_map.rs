#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::lease_map`.
//!
//! Covers monotonic epoch fencing (including across removal), `cancel`/`remove`
//! semantics, batched `renew_all` relative-duration updates with saturating
//! arithmetic, and `reap_expired` cleanup.

use id_core::lease_map::{LeaseMap, RenewFailure, RenewOutcome};

#[test]
fn register_epoch_fencing_survives_removal() {
    let mut map = LeaseMap::new();
    assert!(map.is_empty());
    assert_eq!(map.len(), 0);

    assert_eq!(map.register(1, 100, 2), Ok(()));
    assert_eq!(map.expires_at(1), Some(100));
    assert_eq!(map.len(), 1);

    // Same or lower epoch is rejected as Fenced without mutating expiry.
    assert_eq!(
        map.register(1, 500, 2),
        Err(RenewFailure::Fenced {
            entry_epoch: 2,
            current_epoch: 2,
        })
    );
    assert_eq!(
        map.register(1, 500, 1),
        Err(RenewFailure::Fenced {
            entry_epoch: 1,
            current_epoch: 2,
        })
    );
    assert_eq!(map.expires_at(1), Some(100));

    // Removing the entry does not clear the epoch high-water mark.
    assert!(map.remove(1));
    assert!(!map.remove(1));
    assert_eq!(map.expires_at(1), None);
    assert_eq!(
        map.register(1, 300, 2),
        Err(RenewFailure::Fenced {
            entry_epoch: 2,
            current_epoch: 2,
        })
    );

    // Strictly higher epoch succeeds.
    assert_eq!(map.register(1, 300, 3), Ok(()));
    assert_eq!(map.expires_at(1), Some(300));
}

#[test]
fn renew_all_classifies_live_expired_and_cancelled_in_key_order() {
    let mut map = LeaseMap::new();
    map.register(30, 200, 1).unwrap();
    map.register(10, 50, 1).unwrap();
    map.register(20, 200, 1).unwrap();
    assert!(map.cancel(20));
    assert!(!map.cancel(99));
    assert_eq!(map.expires_at(20), None);

    // At now=50: key 10 is Expired (<= now), key 20 is Cancelled, key 30 Renews to 50+75=125.
    let outcomes = map.renew_all(50, 75);
    assert_eq!(
        outcomes,
        vec![
            (10, RenewOutcome::Failed(RenewFailure::Expired)),
            (20, RenewOutcome::Failed(RenewFailure::Cancelled)),
            (30, RenewOutcome::Renewed { expires_at: 125 }),
        ]
    );
    assert_eq!(map.expires_at(30), Some(125));
    assert_eq!(map.expires_at(20), None);

    // Relative duration saturates cleanly at u64::MAX.
    let sat = map.renew_all(u64::MAX - 5, 20);
    assert_eq!(
        sat,
        vec![
            (10, RenewOutcome::Failed(RenewFailure::Expired)),
            (20, RenewOutcome::Failed(RenewFailure::Cancelled)),
            (30, RenewOutcome::Failed(RenewFailure::Expired)),
        ]
    );

    let mut sat_map = LeaseMap::new();
    sat_map.register(1, u64::MAX, 1).unwrap();
    let sat_out = sat_map.renew_all(u64::MAX - 5, 20);
    assert_eq!(
        sat_out,
        vec![(
            1,
            RenewOutcome::Renewed {
                expires_at: u64::MAX
            }
        )]
    );
}

#[test]
fn reap_expired_drops_only_lapsed_entries_and_preserves_fencing() {
    let mut map = LeaseMap::new();
    map.register(1, 100, 4).unwrap();
    map.register(2, 150, 1).unwrap();
    map.register(3, 200, 1).unwrap();
    map.cancel(1);

    let reaped = map.reap_expired(150);
    assert_eq!(reaped, vec![1, 2]);
    assert_eq!(map.len(), 1);
    assert_eq!(map.expires_at(3), Some(200));

    // Reaped key 1 retains its epoch high-water mark (4).
    assert_eq!(
        map.register(1, 500, 4),
        Err(RenewFailure::Fenced {
            entry_epoch: 4,
            current_epoch: 4,
        })
    );
}
