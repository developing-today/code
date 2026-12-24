//! Cross-module property-based tests for `abuse_terms`, `account_quota`, and
//! `agent_quota_ledger` (`20261224-084852z`).
//!
//! Verifies:
//! - `RateTerms::validate` exact boundary acceptance (`1..=MAX_BURST`,
//!   `1..=MAX_WINDOW_SECS`) and zero/over-max rejection.
//! - `AccountQuotas::validate` nonzero enforcement across all 3 axes and
//!   `FuelRateBudget::try_charge` within-window ceiling & post-window reset.
//! - `AgentQuotaLedger` / `QuotaLedgerStore` checkout exclusivity, spend
//!   preservation across close/reopen, and over-budget `LedgerExhaustion`.

use std::time::{Duration, Instant};

use id_caps::abuse_terms::{AbuseTerms, MAX_BURST, MAX_WINDOW_SECS, RateTerms};
use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_rate_terms_validate_matches_bounds(
        burst in 0u32..=(MAX_BURST + 50),
        window_secs in 0u32..=(MAX_WINDOW_SECS + 50),
    ) {
        let terms = RateTerms::new(burst, window_secs);
        let valid = (1..=MAX_BURST).contains(&burst) && (1..=MAX_WINDOW_SECS).contains(&window_secs);
        prop_assert_eq!(terms.validate().is_ok(), valid);
        if valid {
            let abuse = AbuseTerms { chat: terms };
            prop_assert!(abuse.validate().is_ok());
            let _policy = abuse.chat_policy();
        }
    }

    #[test]
    fn prop_account_quotas_and_fuel_budget_enforce_window_ceiling(
        max_worlds in 0u32..=32u32,
        max_storage in 0u64..=10_000u64,
        limit in 0u64..=10_000u64,
        charge_a in 0u64..=12_000u64,
        charge_b in 0u64..=12_000u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes: max_storage,
            max_fuel_per_second: limit,
        };
        let valid = max_worlds > 0 && max_storage > 0 && limit > 0;
        prop_assert_eq!(quotas.validate().is_ok(), valid);

        let mut budget = FuelRateBudget::new(limit);
        let t0 = Instant::now();
        let res_a = budget.try_charge(t0, charge_a);
        if charge_a <= limit {
            prop_assert!(res_a.is_ok());
            prop_assert_eq!(budget.charged_in_window(), charge_a);
            prop_assert_eq!(budget.total_charged(), charge_a);
            prop_assert_eq!(budget.refusal_count(), 0);
        } else {
            prop_assert!(res_a.is_err());
            prop_assert_eq!(budget.charged_in_window(), 0);
            prop_assert_eq!(budget.refusal_count(), 1);
        }

        // After a full FUEL_RATE_WINDOW elapses, the window resets cleanly.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        let prev_total = budget.total_charged();
        let res_b = budget.try_charge(t1, charge_b);
        if charge_b <= limit {
            prop_assert!(res_b.is_ok());
            prop_assert_eq!(budget.charged_in_window(), charge_b);
            prop_assert_eq!(budget.total_charged(), prev_total.saturating_add(charge_b));
        } else {
            prop_assert!(res_b.is_err());
        }
    }

    #[test]
    fn prop_agent_quota_ledger_preserves_spend_across_store_reopen(
        agent_key in any::<[u8; 32]>(),
        reads_limit in 1u64..=100u64,
        charge_reads in 0u64..=150u64,
        now in 1_000u64..=100_000u64,
    ) {
        let class = QuotaClass {
            budget: Quota {
                reads: reads_limit,
                writes: 10,
                calls: 10,
                bytes: 4096,
            },
            replenishment: Replenishment::Never,
        };
        let mut store = QuotaLedgerStore::new();
        let Ok(mut ledger) = store.open(agent_key, "world-a", "worker", class.clone(), now) else {
            prop_assert!(false, "fresh open must succeed");
            return Ok(());
        };
        prop_assert!(store.is_checked_out(&agent_key, "world-a"));
        // Second concurrent open must fail closed while checked out.
        prop_assert!(store.open(agent_key, "world-a", "worker", class.clone(), now).is_err());

        let charge = Quota {
            reads: charge_reads,
            writes: 0,
            calls: 0,
            bytes: 0,
        };
        prop_assert_eq!(ledger.can_admit(now, charge), charge_reads <= reads_limit);
        let res = ledger.charge(now, charge);
        if charge_reads <= reads_limit {
            prop_assert!(res.is_ok());
            prop_assert_eq!(ledger.spend(now).reads, charge_reads);
        } else {
            prop_assert!(res.is_err());
            prop_assert_eq!(ledger.spend(now).reads, 0);
        }

        let expected_spend = ledger.spend(now);
        prop_assert!(store.close(ledger));
        prop_assert!(!store.is_checked_out(&agent_key, "world-a"));

        // Reopen must preserve prior spend without resetting it.
        let Ok(mut reopened) = store.open(agent_key, "world-a", "worker", class, now + 10) else {
            prop_assert!(false, "reopen after close must succeed");
            return Ok(());
        };
        prop_assert_eq!(reopened.spend(now + 10), expected_spend);
        prop_assert_eq!(reopened.agent_key(), &agent_key);
        let _ = AgentQuotaLedger::open(agent_key, "world-b", "worker", QuotaClass {
            budget: Quota::zero(),
            replenishment: Replenishment::Never,
        }, now);
    }
}
