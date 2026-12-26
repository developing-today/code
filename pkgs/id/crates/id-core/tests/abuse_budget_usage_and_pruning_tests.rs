#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{
    AbuseEvaluator, AbusePolicy, BucketLimits, BudgetLimit, BudgetPolicy, Direction,
};

#[test]
fn budget_usage_decays_and_pruning_evicts_only_idle_state() {
    let policy = AbusePolicy {
        authorized: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 10,
            bytes_per_sec: 1_000,
            byte_burst: 1_000,
        },
        pre_authorization: BucketLimits {
            frames_per_sec: 10,
            frame_burst: 10,
            bytes_per_sec: 1_000,
            byte_burst: 1_000,
        },
        max_connections_per_peer: 4,
    };
    let budgets = BudgetPolicy {
        app_inbound: vec![BudgetLimit::bytes(1_000, 10_000)],
        app_outbound: vec![],
        per_peer: vec![BudgetLimit::bytes(1_000, 10_000)],
        per_world: vec![],
        per_ip: vec![],
        counterparty_overrides: vec![],
    };
    let mut eval = AbuseEvaluator::with_budgets(policy, [0u8; 32], budgets);
    let p_idle = [1u8; 32];
    let p_open = [2u8; 32];

    let _conn = eval.open_connection(p_open, 0).unwrap();
    eval.check_frame_and_bytes_budgeted(p_idle, true, 100, Direction::Inbound, None, 0)
        .unwrap();

    let usage_now = eval.budget_usage(0);
    assert_eq!(usage_now.len(), 2);
    assert!(
        usage_now
            .iter()
            .all(|(_, _, u)| u.bytes == 100 && u.messages == 1)
    );

    // At t=0, p_idle has drained buckets so neither endpoint is evicted.
    assert_eq!(eval.prune_idle_endpoints(0), 0);

    // At t=5_000, p_idle buckets are full and it has no open connections -> evicted; p_open stays.
    assert_eq!(eval.prune_idle_endpoints(5_000), 1);

    // Budget scopes aged out after 2*window_ms (2_000 ms).
    assert!(
        eval.budget_usage(5_000)
            .iter()
            .all(|(_, _, u)| u.bytes == 0)
    );
    assert_eq!(eval.prune_budget_state(5_000), 2);
    assert_eq!(
        eval.budget_usage(5_000),
        [] as [(
            id_core::abuse::BudgetScope,
            id_core::abuse::BudgetLimit,
            id_core::abuse::BudgetUsage
        ); 0]
    );

    assert_eq!(eval.prune_counters(5_000, 1_000), 1);
}
