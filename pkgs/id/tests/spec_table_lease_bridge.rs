#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Spec-derived test tables for `id_core::lease_bridge`.
//!
//! Covers `track_received` local-clock anchoring with transit margin and
//! `renew_against` per-lease outcomes across live renewals, independent clock
//! domains, epoch mismatches (`StaleEpoch`), and grantor-side expiry writeback.

use id_core::lease::{LeaseDomain, LeaseError, LeasePolicy, LeaseTable};
use id_core::lease_bridge::{BatchRenewal, renew_against, track_received};
use id_core::lease_map::LeaseMap;

fn make_table() -> LeaseTable {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::Capability,
        LeasePolicy {
            max_ttl_ms: 30_000,
            max_renew_ttl_ms: 30_000,
            renewable: true,
            exclusive: false,
        },
    );
    table
}

#[test]
fn track_received_and_renew_against_keep_independent_clocks_and_margins() {
    let mut table = make_table();
    let lease = table
        .grant(LeaseDomain::Capability, "alice", [1; 32], 10_000, 50_000)
        .unwrap();

    // Holder clock starts at 1_000 with transit margin 200 -> local deadline 10_800.
    let mut map = LeaseMap::new();
    track_received(&mut map, &lease, 1_000, 200).unwrap();
    assert_eq!(map.expires_at(lease.id.0), Some(10_800));

    // Renew with requested_ttl=60_000 (capped by policy to 30_000), reply at 5_500, margin 500.
    let answers = renew_against(
        &mut map,
        "alice",
        &mut table,
        60_000,
        5_000,
        54_000,
        5_500,
        500,
    );
    assert_eq!(answers.len(), 1);
    match &answers[0] {
        (id, BatchRenewal::Renewed { lease: renewed, deadline }) => {
            assert_eq!(*id, lease.id);
            assert_eq!(renewed.granted_ttl_ms, 30_000);
            assert_eq!(*deadline, 35_000);
        }
        other => panic!("expected Renewed, got {other:?}"),
    }
    assert_eq!(map.expires_at(lease.id.0), Some(35_000));
    assert!(table.is_live(lease.id, 83_999));
    assert!(!table.is_live(lease.id, 84_000));
}

#[test]
fn renew_against_handles_stale_epoch_and_grantor_expiry_per_lease() {
    let mut table = make_table();
    let live = table
        .grant(LeaseDomain::Capability, "alice", [1; 32], 10_000, 0)
        .unwrap();
    let stale_target = table
        .grant(LeaseDomain::Capability, "alice", [2; 32], 10_000, 0)
        .unwrap();
    let expired_on_grantor = table
        .grant(LeaseDomain::Capability, "alice", [3; 32], 1_000, 0)
        .unwrap();

    let mut map = LeaseMap::new();
    track_received(&mut map, &live, 0, 0).unwrap();
    // Register stale_target with mismatched epoch (99 vs grantor's 1).
    map.register(stale_target.id.0, 10_000, 99).unwrap();
    // Register expired_on_grantor as if holder still thinks it lives until 10_000.
    map.register(expired_on_grantor.id.0, 10_000, expired_on_grantor.epoch)
        .unwrap();

    // At holder_now=2_000, grantor_now=2_000:
    // - live renews
    // - stale_target fails with StaleEpoch without mutating its local deadline
    // - expired_on_grantor fails with Expired and is marked expired locally at holder_now
    let answers = renew_against(
        &mut map,
        "alice",
        &mut table,
        5_000,
        2_000,
        2_000,
        2_100,
        100,
    );
    assert_eq!(answers.len(), 3);

    assert!(matches!(
        &answers[0],
        (id, BatchRenewal::Renewed { deadline: 7_000, .. }) if *id == live.id
    ));
    assert_eq!(
        answers[1],
        (
            stale_target.id,
            BatchRenewal::Failed(LeaseError::StaleEpoch {
                presented: 99,
                current: stale_target.epoch,
            })
        )
    );
    assert_eq!(
        answers[2],
        (
            expired_on_grantor.id,
            BatchRenewal::Failed(LeaseError::Expired(expired_on_grantor.id))
        )
    );

    assert_eq!(map.expires_at(live.id.0), Some(7_000));
    assert_eq!(map.expires_at(stale_target.id.0), Some(10_000));
    assert_eq!(map.expires_at(expired_on_grantor.id.0), Some(2_000));

    // Subsequent round at holder_now=2_000 skips the now-expired entry.
    let next = renew_against(
        &mut map,
        "alice",
        &mut table,
        5_000,
        2_000,
        2_000,
        2_100,
        100,
    );
    assert_eq!(next.len(), 2);
}
