#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore, spend_by_role};
use id_caps::fuel_budget::{
    BudgetGrant, BudgetRefusal, ExecutionOutcome, FuelLedger, FuelQuote, Measurement,
};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn make_grant(
    grant_id: &str,
    parent: Option<&str>,
    payer: &str,
    executor: Option<&str>,
    effects: &[&str],
    expires_at_ms: u64,
) -> BudgetGrant {
    BudgetGrant {
        grant_id: grant_id.to_owned(),
        parent: parent.map(str::to_owned),
        payer: payer.to_owned(),
        executor: executor.map(str::to_owned),
        effect_classes: effects.iter().map(|s| (*s).to_owned()).collect(),
        expires_at_ms,
        revoked: false,
    }
}

fn make_quote(
    quote_id: &str,
    payer: &str,
    executor: &str,
    effects: &[&str],
    max_guest_units: u64,
    max_host_units: u64,
    trap_guest_charge: u64,
    expires_at_ms: u64,
) -> FuelQuote {
    FuelQuote {
        quote_id: quote_id.to_owned(),
        app_digest: "blake3:app".to_owned(),
        executor: executor.to_owned(),
        payer: payer.to_owned(),
        effect_classes: effects.iter().map(|s| (*s).to_owned()).collect(),
        max_guest_units,
        max_host_units,
        trap_guest_charge,
        schedule_version: 1,
        expires_at_ms,
    }
}

proptest! {
    #[test]
    fn fuel_ledger_split_reserve_settle_conserves_units_and_rejects_widening(
        total in 100_u64..100_000,
        split_pct in 1_u64..=90,
        guest_max in 1_u64..200,
        host_max in 0_u64..200,
        trap_pct in 0_u64..=100,
        used_guest_pct in 0_u64..=100,
        used_host_pct in 0_u64..=100,
        outcome_kind in 0_u8..3,
    ) {
        let split_amount = (total * split_pct) / 100;
        let max_total = guest_max + host_max;
        prop_assume!(split_amount >= max_total);

        let trap_charge = (guest_max * trap_pct) / 100;
        let used_guest = (guest_max * used_guest_pct) / 100;
        let used_host = (host_max * used_host_pct) / 100;

        let mut ledger = FuelLedger::new();
        let parent = make_grant("g-parent", None, "acct-1", Some("exec-a"), &["net", "kv"], 10_000);
        ledger.issue(parent, total).unwrap();

        // Widening expiry or executor on split must be refused.
        let wide_expiry = make_grant("g-wide-exp", Some("g-parent"), "acct-1", Some("exec-a"), &["net"], 10_001);
        prop_assert_eq!(ledger.split(wide_expiry, 1, 500), Err(BudgetRefusal::Widening));

        let wide_exec = make_grant("g-wide-exec", Some("g-parent"), "acct-1", None, &["net"], 9_000);
        prop_assert_eq!(ledger.split(wide_exec, 1, 500), Err(BudgetRefusal::Widening));

        // Valid narrowed child split.
        let child = make_grant("g-child", Some("g-parent"), "acct-1", Some("exec-a"), &["net"], 9_000);
        ledger.split(child, split_amount, 500).unwrap();

        let quote = make_quote("q-1", "acct-1", "exec-a", &["net"], guest_max, host_max, trap_charge, 8_000);
        ledger.reserve("inv-1", "g-child", &quote, 500).unwrap();
        // Idempotent reserve with identical inputs succeeds.
        ledger.reserve("inv-1", "g-child", &quote, 500).unwrap();

        let outcome = match outcome_kind {
            0 => ExecutionOutcome::Succeeded,
            1 => ExecutionOutcome::Trapped,
            _ => ExecutionOutcome::NotStarted,
        };
        let measurement = Measurement {
            outcome,
            guest_units: used_guest,
            host_units: used_host,
            effect_receipts: vec!["r-1".to_owned()],
        };
        let receipt = ledger.settle("inv-1", &measurement).unwrap();
        // Idempotent settle returns identical receipt.
        let receipt_again = ledger.settle("inv-1", &measurement).unwrap();
        prop_assert_eq!(&receipt, &receipt_again);

        let expected_debited = match outcome {
            ExecutionOutcome::Succeeded => used_guest + used_host,
            ExecutionOutcome::Trapped => trap_charge + used_host,
            ExecutionOutcome::NotStarted => 0,
        };
        prop_assert_eq!(receipt.debited_guest + receipt.debited_host, expected_debited);
        prop_assert_eq!(receipt.debited_guest + receipt.debited_host + receipt.released, max_total);

        let parent_bal = ledger.balance("g-parent").unwrap();
        let child_bal = ledger.balance("g-child").unwrap();
        prop_assert_eq!(parent_bal.available + parent_bal.reserved + parent_bal.consumed, total - split_amount);
        prop_assert_eq!(child_bal.available + child_bal.reserved + child_bal.consumed, split_amount);
        prop_assert_eq!(child_bal.reserved, 0);
        prop_assert_eq!(child_bal.consumed, expected_debited);
    }

    #[test]
    fn account_quotas_validation_and_fuel_rate_budget_window_reset(
        max_worlds in 0_u32..16,
        max_storage in 0_u64..10_000,
        limit in 1_u64..1_000,
        first_charge in 0_u64..500,
        second_charge in 1_u64..1_500,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        if max_worlds == 0 || max_storage == 0 {
            prop_assert!(quotas.validate().is_err());
        } else {
            prop_assert!(quotas.validate().is_ok());
        }

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let r1 = budget.try_charge(t0, first_charge);
        if first_charge <= limit {
            prop_assert!(r1.is_ok());
            prop_assert_eq!(budget.charged_in_window(), first_charge);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            prop_assert!(r1.is_err());
            prop_assert_eq!(budget.charged_in_window(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        let in_window_before = budget.charged_in_window();
        let r2 = budget.try_charge(t0 + Duration::from_millis(200), second_charge);
        if in_window_before.saturating_add(second_charge) <= limit {
            prop_assert!(r2.is_ok());
            prop_assert_eq!(budget.charged_in_window(), in_window_before + second_charge);
        } else {
            let err = r2.unwrap_err();
            prop_assert_eq!(err.limit_per_second, limit);
            prop_assert_eq!(err.charged_in_window, in_window_before);
            prop_assert_eq!(err.requested_fuel, second_charge);
        }

        // After FUEL_RATE_WINDOW elapses, a charge within limit succeeds and resets window.
        let t_next = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        let after_reset = second_charge.min(limit);
        prop_assert!(budget.try_charge(t_next, after_reset).is_ok());
        prop_assert_eq!(budget.charged_in_window(), after_reset);
    }

    #[test]
    fn agent_quota_ledger_store_checkout_generation_and_replenishment(
        budget_frames in 5_u64..100,
        charge_a in 1_u64..50,
        charge_b in 1_u64..50,
        replenish_every in 10_u64..120,
        replenish_amt in 1_u64..30,
        agent_byte in 1_u8..250,
    ) {
        let class = QuotaClass {
            budget: Quota {
                frames: budget_frames,
                tool_calls: budget_frames,
                program_invocations: budget_frames,
            },
            replenishment: Some(Replenishment {
                every_secs: replenish_every,
                amount: Quota {
                    frames: replenish_amt,
                    tool_calls: replenish_amt,
                    program_invocations: replenish_amt,
                },
            }),
        };

        let key = [agent_byte; 32];
        let mut store = QuotaLedgerStore::new();
        let mut stale = store.open(key, "world-1", "scout", class.clone(), 100).unwrap();
        prop_assert!(store.is_checked_out(&key, "world-1"));
        // Double checkout is refused.
        prop_assert!(store.open(key, "world-1", "scout", class.clone(), 100).is_err());

        let c1 = charge_a.min(budget_frames);
        stale.charge(100, Quota { frames: c1, tool_calls: 0, program_invocations: 0 }).unwrap();

        // Force-release simulates dropped handle; new holder opens with higher generation.
        let _released = store.release(&key, "world-1");
        let mut fresh = store.open(key, "world-1", "scout", class.clone(), 100).unwrap();
        let c2 = charge_b.min(budget_frames);
        fresh.charge(100, Quota { frames: c2, tool_calls: 0, program_invocations: 0 }).unwrap();

        // Closing stale handle must return false and not clear fresh checkout.
        prop_assert!(!store.close(stale));
        prop_assert!(store.is_checked_out(&key, "world-1"));

        // Closing fresh handle succeeds and persists spend.
        prop_assert!(store.close(fresh));
        prop_assert!(!store.is_checked_out(&key, "world-1"));
        prop_assert_eq!(store.spend_for_agent(&key, "world-1", 100).unwrap().frames, c2);

        // After one replenishment interval, effective spend drops by replenish_amt (floored at 0).
        let after = store.spend_for_agent(&key, "world-1", 100 + replenish_every).unwrap();
        prop_assert_eq!(after.frames, c2.saturating_sub(replenish_amt));

        // Standalone spend_by_role agrees with store aggregation.
        let mut standalone = vec![AgentQuotaLedger::open(key, "world-1", "scout", class, 100)];
        standalone[0].charge(100, Quota { frames: c2, tool_calls: 0, program_invocations: 0 }).unwrap();
        let by_role = spend_by_role(&mut standalone, 100 + replenish_every);
        prop_assert_eq!(by_role.get("scout").unwrap().frames, c2.saturating_sub(replenish_amt));
    }
}
