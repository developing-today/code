#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{
    AbuseEvaluator, AbusePolicy, BucketLimits, BudgetLimit, BudgetPolicy, Counters, Direction,
    RefusalReason,
};

#[test]
fn budgeted_frame_and_bytes_records_direction_and_preserves_buckets_on_refusal() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 1,
            bytes_per_sec: 1000,
            byte_burst: 1000,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 1,
            bytes_per_sec: 1000,
            byte_burst: 1000,
        },
        max_connections_per_peer: 4,
    };
    let budgets = BudgetPolicy {
        app_inbound: vec![BudgetLimit::bytes(10_000, 100)],
        app_outbound: vec![BudgetLimit::bytes(10_000, 500)],
        per_peer: vec![BudgetLimit::bytes(10_000, 500)],
        per_world: vec![],
        per_ip: vec![],
        counterparty_overrides: vec![],
    };
    let local = [0u8; 32];
    let peer = [6u8; 32];
    let mut eval = AbuseEvaluator::with_budgets(policy, local, budgets);

    // Exceeds app_inbound=100; must NOT consume the 1 frame token.
    assert_eq!(
        eval.check_frame_and_bytes_budgeted(peer, true, 150, Direction::Inbound, None, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::BudgetExhausted
    );
    assert!(eval.counters().get(&local, &peer).is_none());

    // Frame token is still available for an outbound 150-byte frame.
    assert!(
        eval.check_frame_and_bytes_budgeted(peer, true, 150, Direction::Outbound, None, 1_000)
            .is_ok()
    );
    let dir = eval.counters().snapshot_directional();
    assert_eq!(dir.len(), 1);
    assert_eq!(
        dir[0].1.outbound,
        Counters {
            frames: 1,
            bytes: 150
        }
    );
}
