#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    missing_debug_implementations
)]

use id_core::abuse::{
    AbuseEvaluator, AbusePolicy, BudgetLimit, BudgetPolicy, Direction, RefusalReason,
};

#[test]
fn check_budget_enforces_byte_and_message_caps_and_rolls_over() {
    let peer = [3u8; 32];
    let mut no_budgets = AbuseEvaluator::new(AbusePolicy::default(), [0u8; 32]);
    assert!(no_budgets.budgets().is_none());
    assert!(
        no_budgets
            .check_budget(Direction::Inbound, peer, None, 10_000, 0)
            .is_ok()
    );

    let budgets = BudgetPolicy {
        app_inbound: vec![BudgetLimit {
            window_ms: 1_000,
            bytes_per_window: 500,
            messages_per_window: 2,
        }],
        app_outbound: vec![],
        per_peer: vec![],
        per_world: vec![],
        per_ip: vec![],
        counterparty_overrides: vec![],
    };
    let mut eval = AbuseEvaluator::with_budgets(AbusePolicy::default(), [0u8; 32], budgets);
    assert!(eval.budgets().is_some());

    assert!(
        eval.check_budget(Direction::Inbound, peer, None, 100, 1_000)
            .is_ok()
    );
    assert!(
        eval.check_budget(Direction::Inbound, peer, None, 100, 1_000)
            .is_ok()
    );
    // Third message in same window hits messages_per_window = 2.
    assert_eq!(
        eval.check_budget(Direction::Inbound, peer, None, 10, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::BudgetExhausted
    );

    // After 2 full windows (2_000 ms), previous and current windows are empty.
    assert!(
        eval.check_budget(Direction::Inbound, peer, None, 500, 3_000)
            .is_ok()
    );
}
