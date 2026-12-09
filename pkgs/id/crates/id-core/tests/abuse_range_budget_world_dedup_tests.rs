#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{AbuseEvaluator, AbusePolicy, BudgetLimit, BudgetPolicy, RefusalReason};

#[test]
fn range_budget_deduplicates_worlds_and_refuses_atomically() {
    let budgets = BudgetPolicy {
        app_inbound: vec![],
        app_outbound: vec![],
        per_peer: vec![BudgetLimit::bytes(10_000, 1_000)],
        per_world: vec![BudgetLimit::bytes(10_000, 200)],
        per_ip: vec![],
        counterparty_overrides: vec![],
    };
    let mut eval = AbuseEvaluator::with_budgets(AbusePolicy::default(), [0u8; 32], budgets);
    let peer = [4u8; 32];

    // Passing "w1" twice charges "w1" once (150 <= 200), not twice (300 > 200).
    let dup_worlds = vec!["w1".to_string(), "w1".to_string()];
    assert!(
        eval.check_range_budget(peer, &dup_worlds, 150, 1_000)
            .is_ok()
    );

    // Charging ["w1", "w2"] for 100 fails on "w1" (150 + 100 > 200) and must NOT charge "w2".
    let both = vec!["w1".to_string(), "w2".to_string()];
    assert_eq!(
        eval.check_range_budget(peer, &both, 100, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::BudgetExhausted
    );
    // "w2" still has its full 200-byte allowance.
    assert!(
        eval.check_range_budget(peer, &["w2".to_string()], 200, 1_000)
            .is_ok()
    );
}
