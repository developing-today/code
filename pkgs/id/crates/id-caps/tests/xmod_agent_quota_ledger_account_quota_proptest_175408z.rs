//! Cross-module property-based tests for [`id_caps::agent_quota_ledger`] and
//! [`id_caps::account_quota`].
//!
//! Verifies `AccountQuotas` validation, `FuelRateBudget` window conservation
//! and rollover, `AgentQuotaLedger` charge conservation and replenishment, and
//! `QuotaLedgerStore` checkout exclusivity and spend persistence across rejoin.

use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

proptest! {
    #[test]
    fn account_quotas_validation_and_fuel_rate_budget_conservation(
        max_worlds in 1u32..=128u32,
        max_storage_bytes in 1u64..=10_000_000u64,
        limit in 1u64..=10_000u64,
        first_charge in 0u64..=12_000u64,
        second_charge in 0u64..=12_000u64,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second: limit,
        };
        prop_assert!(quotas.validate().is_ok());

        let zero_worlds = AccountQuotas {
            max_worlds: 0,
            ..quotas
        };
        prop_assert!(zero_worlds.validate().is_err());

        let mut budget = quotas.fuel_budget();
        let t0 = Instant::now();

        let admit1 = budget.would_admit(t0, first_charge);
        let res1 = budget.try_charge(t0, first_charge);
        prop_assert_eq!(admit1, res1.is_ok());
        prop_assert_eq!(
            budget.charged_in_window().saturating_add(budget.remaining_in_window()),
            budget.limit_per_second()
        );

        let before_second = budget.charged_in_window();
        let refusals_before = budget.refusal_count();
        let res2 = budget.try_charge(t0, second_charge);
        if res2.is_err() {
            prop_assert_eq!(budget.charged_in_window(), before_second);
            prop_assert_eq!(budget.refusal_count(), refusals_before + 1);
        }

        // Advancing by one full window restores the entire per-second limit.
        let t1 = t0 + FUEL_RATE_WINDOW;
        prop_assert_eq!(budget.remaining_at(t1), limit);
    }

    #[test]
    fn ledger_charge_conservation_and_store_checkout_exclusivity(
        agent_byte in any::<u8>(),
        budget_calls in 1u64..=50u64,
        charge1 in 0u64..=60u64,
        charge2 in 0u64..=60u64,
    ) {
        let key = [agent_byte; 32];
        let world = "arena";
        let now = 1_700_000_000u64;
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: budget_calls,
                program_invocations: 100,
            },
            replenishment: None,
        };

        let mut store = QuotaLedgerStore::new();
        let opened = store.open(key, world, "participant", class, now);
        prop_assert!(opened.is_ok());
        prop_assert!(store.is_checked_out(&key, world));

        // Second concurrent open for the same (agent, world) must be refused.
        let dup_open = store.open(key, world, "participant", class, now);
        prop_assert!(dup_open.is_err());

        if let Ok(mut ledger) = opened {
            let q1 = Quota {
                frames: 0,
                tool_calls: charge1,
                program_invocations: 0,
            };
            let expected_admit1 = ledger.can_admit(now, q1);
            let res1 = ledger.charge(now, q1);
            prop_assert_eq!(expected_admit1, res1.is_ok());

            let spend_after_1 = ledger.spend(now).tool_calls;
            let q2 = Quota {
                frames: 0,
                tool_calls: charge2,
                program_invocations: 0,
            };
            let res2 = ledger.charge(now, q2);
            if res2.is_err() {
                prop_assert_eq!(ledger.spend(now).tool_calls, spend_after_1);
            } else {
                prop_assert_eq!(ledger.spend(now).tool_calls, spend_after_1 + charge2);
            }

            let recorded_spend = ledger.spend(now);
            prop_assert!(store.close(ledger));
            prop_assert!(!store.is_checked_out(&key, world));

            // Reopening must preserve accumulated spend (never resets on rejoin).
            let reopened = store.open(key, world, "participant", class, now + 5);
            prop_assert!(reopened.is_ok());
            if let Ok(mut ledger2) = reopened {
                prop_assert_eq!(ledger2.spend(now + 5), recorded_spend);
            }
        }
    }

    #[test]
    fn replenishment_and_fuel_rollover_never_underflow(
        budget_calls in 1u64..=100u64,
        spent in 0u64..=100u64,
        every_secs in 1u64..=60u64,
        replenish_amt in 1u64..=50u64,
        elapsed_secs in 0u64..=180u64,
    ) {
        let initial_spend = spent.min(budget_calls);
        let class = QuotaClass {
            budget: Quota {
                frames: 100,
                tool_calls: budget_calls,
                program_invocations: 100,
            },
            replenishment: Some(Replenishment {
                every_secs,
                amount: Quota {
                    frames: 10,
                    tool_calls: replenish_amt,
                    program_invocations: 10,
                },
            }),
        };
        let t0 = 1_700_000_000u64;
        let mut ledger = AgentQuotaLedger::open([9u8; 32], "arena", "participant", class, t0);
        let charge = Quota {
            frames: 0,
            tool_calls: initial_spend,
            program_invocations: 0,
        };
        prop_assert!(ledger.charge(t0, charge).is_ok());

        let later = t0.saturating_add(elapsed_secs);
        let after_spend = ledger.spend(later).tool_calls;
        prop_assert!(after_spend <= initial_spend);

        let ticks = elapsed_secs / every_secs;
        let regained = ticks.saturating_mul(replenish_amt);
        prop_assert_eq!(after_spend, initial_spend.saturating_sub(regained));

        // Parallel FuelRateBudget rollover check using Duration::from_secs.
        let mut fuel = FuelRateBudget::new(budget_calls);
        let start = Instant::now();
        prop_assert!(fuel.try_charge(start, initial_spend).is_ok());
        let later_inst = start + Duration::from_secs(elapsed_secs);
        if elapsed_secs >= 1 {
            prop_assert_eq!(fuel.remaining_at(later_inst), budget_calls);
        } else {
            prop_assert_eq!(fuel.remaining_at(later_inst), budget_calls - initial_spend);
        }
    }
}
