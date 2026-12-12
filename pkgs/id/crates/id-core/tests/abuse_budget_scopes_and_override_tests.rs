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
use std::net::IpAddr;

#[test]
fn check_budget_applies_override_and_direct_ip_atomically() {
    let vip = [10u8; 32];
    let other = [11u8; 32];
    let ip: IpAddr = "198.51.100.7".parse().unwrap();

    let budgets = BudgetPolicy {
        app_inbound: vec![BudgetLimit::bytes(10_000, 10_000)],
        app_outbound: vec![BudgetLimit::bytes(10_000, 10_000)],
        per_peer: vec![BudgetLimit::bytes(10_000, 100)],
        per_world: vec![],
        per_ip: vec![BudgetLimit::bytes(10_000, 150)],
        counterparty_overrides: vec![(vip, vec![BudgetLimit::bytes(10_000, 500)])],
    };
    let mut eval = AbuseEvaluator::with_budgets(AbusePolicy::default(), [0u8; 32], budgets);

    // VIP override allows 300 bytes without direct IP (exceeds default per_peer=100).
    assert!(
        eval.check_budget(Direction::Inbound, vip, None, 300, 1_000)
            .is_ok()
    );

    // With direct IP, 160 bytes exceeds per_ip=150 -> refused atomically (no charge).
    assert_eq!(
        eval.check_budget(Direction::Inbound, vip, Some(ip), 160, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::BudgetExhausted
    );
    // 150 bytes still fits in per_ip because the refused 160 was not recorded.
    assert!(
        eval.check_budget(Direction::Inbound, vip, Some(ip), 150, 1_000)
            .is_ok()
    );

    // Default peer hits per_peer=100.
    assert_eq!(
        eval.check_budget(Direction::Outbound, other, None, 101, 1_000)
            .unwrap_err()
            .reason,
        RefusalReason::BudgetExhausted
    );
}
