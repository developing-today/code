//! Offline-replay verification tests for `id_core::lease_bridge`.
//!
//! Covers independent holder/grantor monotonic clock anchoring, transit-margin
//! saturation, stale-epoch non-mutation fencing, expired/unknown pruning across
//! repeated replay rounds, and deterministic batch ordering.

use id_core::lease::{LeaseDomain, LeaseError, LeasePolicy, LeaseTable};
use id_core::lease_bridge::{BatchRenewal, renew_against, track_received};
use id_core::lease_map::LeaseMap;

const SCOPE_A: [u8; 32] = [0x11; 32];
const SCOPE_B: [u8; 32] = [0x22; 32];

fn make_table() -> LeaseTable {
    let mut table = LeaseTable::new();
    table.set_policy(
        LeaseDomain::Capability,
        LeasePolicy {
            max_ttl_ms: 60_000,
            max_renew_ttl_ms: 30_000,
            renewable: true,
            exclusive: false,
        },
    );
    table
}

#[test]
fn offline_replay_anchors_renewal_on_holder_clock_independent_of_grantor_skew() {
    let mut table = make_table();
    let grant = table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 10_000, 5_000_000);
    assert!(grant.is_ok());
    if let Ok(lease) = grant {
        let mut map = LeaseMap::new();
        let tracked = track_received(&mut map, &lease, 1_000, 200);
        assert!(tracked.is_ok());
        assert_eq!(map.expires_at(lease.id.0), Some(10_800));

        let answers = renew_against(
            &mut map, "alice", &mut table, 45_000, // capped to max_renew_ttl_ms = 30_000
            2_000, 5_001_000, 2_350, 150,
        );
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].0, lease.id);
        let expected_deadline = 2_350 + (30_000 - 150);
        assert!(matches!(
            answers[0].1,
            BatchRenewal::Renewed { deadline, .. } if deadline == expected_deadline
        ));
        assert_eq!(map.expires_at(lease.id.0), Some(expected_deadline));
    }
}

#[test]
fn offline_replay_stale_epoch_fences_without_mutating_holder_or_grantor() {
    let mut table = make_table();
    let grant = table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 5_000, 100);
    assert!(grant.is_ok());
    if let Ok(lease) = grant {
        let mut map = LeaseMap::new();
        let stale_epoch = lease.epoch + 7;
        let reg = map.register(lease.id.0, 5_100, stale_epoch);
        assert!(reg.is_ok());

        let answers = renew_against(&mut map, "alice", &mut table, 10_000, 200, 200, 250, 10);
        assert_eq!(answers.len(), 1);
        assert_eq!(
            answers[0],
            (
                lease.id,
                BatchRenewal::Failed(LeaseError::StaleEpoch {
                    presented: stale_epoch,
                    current: lease.epoch,
                })
            )
        );
        // Neither holder deadline nor grantor live lease is mutated.
        assert_eq!(map.expires_at(lease.id.0), Some(5_100));
        assert_eq!(table.live_lease(lease.id, 200), Some(&lease));
    }
}

#[test]
fn offline_replay_expired_grantor_lease_prunes_holder_on_subsequent_round() {
    let mut table = make_table();
    let grant = table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 1_000, 0);
    assert!(grant.is_ok());
    if let Ok(lease) = grant {
        let mut map = LeaseMap::new();
        // Holder believes lease lives until 10_000, but grantor expires at 1_000.
        let reg = map.register(lease.id.0, 10_000, lease.epoch);
        assert!(reg.is_ok());

        let round1 = renew_against(&mut map, "alice", &mut table, 5_000, 500, 2_000, 550, 0);
        assert_eq!(round1.len(), 1);
        assert_eq!(
            round1[0],
            (
                lease.id,
                BatchRenewal::Failed(LeaseError::Expired(lease.id))
            )
        );
        // Holder clamps local expiry to holder_now (500).
        assert_eq!(map.expires_at(lease.id.0), Some(500));

        // Replaying at holder_now = 500 skips the pruned entry completely.
        let round2 = renew_against(&mut map, "alice", &mut table, 5_000, 500, 2_000, 550, 0);
        assert!(round2.is_empty());
    }
}

#[test]
fn offline_replay_margin_saturation_never_underflows_or_overflows_deadline() {
    let mut table = make_table();
    let grant = table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 1_000, 0);
    assert!(grant.is_ok());
    if let Ok(lease) = grant {
        let mut map = LeaseMap::new();
        let tracked = track_received(&mut map, &lease, 100, u64::MAX);
        assert!(tracked.is_ok());
        // Margin >= TTL leaves deadline at received_at (100), never underflowing.
        assert_eq!(map.expires_at(lease.id.0), Some(100));

        let mut map_max = LeaseMap::new();
        let reg = map_max.register(lease.id.0, 1_000, lease.epoch);
        assert!(reg.is_ok());
        let answers = renew_against(
            &mut map_max,
            "alice",
            &mut table,
            5_000,
            100,
            100,
            u64::MAX - 10,
            0,
        );
        assert_eq!(answers.len(), 1);
        assert_eq!(map_max.expires_at(lease.id.0), Some(u64::MAX));
    }
}

#[test]
fn offline_replay_mixed_batch_preserves_deterministic_key_order_and_isolates_failures() {
    let mut table = make_table();
    let g1 = table.grant(LeaseDomain::Capability, "alice", SCOPE_A, 5_000, 0);
    let g2 = table.grant(LeaseDomain::Capability, "alice", SCOPE_B, 5_000, 0);
    let g3 = table.grant(LeaseDomain::Capability, "bob", SCOPE_B, 5_000, 0);
    assert!(g1.is_ok() && g2.is_ok() && g3.is_ok());

    if let (Ok(l1), Ok(l2), Ok(l3)) = (g1, g2, g3) {
        let mut map = LeaseMap::new();
        assert!(map.register(l1.id.0, 5_000, l1.epoch + 1).is_ok()); // stale epoch
        assert!(track_received(&mut map, &l2, 0, 0).is_ok()); // valid alice
        assert!(track_received(&mut map, &l3, 0, 0).is_ok()); // wrong holder (bob)

        let answers = renew_against(&mut map, "alice", &mut table, 4_000, 100, 100, 120, 20);
        assert_eq!(answers.len(), 3);
        assert_eq!(answers[0].0, l1.id);
        assert_eq!(answers[1].0, l2.id);
        assert_eq!(answers[2].0, l3.id);

        assert!(matches!(
            answers[0].1,
            BatchRenewal::Failed(LeaseError::StaleEpoch { .. })
        ));
        assert!(matches!(
            answers[1].1,
            BatchRenewal::Renewed {
                deadline: 4_100,
                ..
            }
        ));
        assert!(matches!(
            answers[2].1,
            BatchRenewal::Failed(LeaseError::WrongHolder { .. })
        ));
    }
}
