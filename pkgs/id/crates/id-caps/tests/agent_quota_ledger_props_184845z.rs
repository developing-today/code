#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_caps::agent_quota_ledger` (Run 38, 20261223-184845z).

use id_caps::agent_quota_ledger::{AgentQuotaLedger, LedgerCheckedOut, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn quota_of(frames: u64, tool_calls: u64, program_invocations: u64) -> Quota {
    Quota {
        frames,
        tool_calls,
        program_invocations,
    }
}

fn class_with(budget: Quota, replenishment: Option<(u64, Quota)>) -> QuotaClass {
    QuotaClass {
        budget,
        replenishment: replenishment.map(|(every_secs, amount)| Replenishment {
            every_secs,
            amount,
        }),
    }
}

proptest! {
    #[test]
    fn can_admit_matches_charge_and_failed_charge_mutates_nothing(
        budget_calls in 0u64..200u64,
        first_charge in 0u64..150u64,
        second_charge in 0u64..150u64,
        t0 in 0u64..10_000u64,
    ) {
        let class = class_with(quota_of(0, budget_calls, 0), None);
        let mut ledger = AgentQuotaLedger::open([1; 32], "world-a", "archivist", class, t0);

        let q1 = quota_of(0, first_charge, 0);
        let admit1 = ledger.can_admit(t0, q1);
        let before1 = ledger.spend_at(t0);
        let res1 = ledger.charge(t0, q1);
        prop_assert_eq!(admit1, res1.is_ok());
        if res1.is_err() {
            prop_assert_eq!(ledger.spend_at(t0), before1);
        }

        let q2 = quota_of(0, second_charge, 0);
        let admit2 = ledger.can_admit(t0 + 1, q2);
        let before2 = ledger.spend_at(t0 + 1);
        let res2 = ledger.charge(t0 + 1, q2);
        prop_assert_eq!(admit2, res2.is_ok());
        if res2.is_err() {
            prop_assert_eq!(ledger.spend_at(t0 + 1), before2);
        }
    }

    #[test]
    fn replenishment_reduces_spend_monotonically_and_handles_backwards_clock(
        budget_calls in 10u64..500u64,
        initial_spend in 1u64..500u64,
        every_secs in 1u64..300u64,
        replenish_amount in 1u64..100u64,
        ticks in 0u64..10u64,
        sub_tick in 0u64..300u64,
    ) {
        let initial_spend = initial_spend.min(budget_calls);
        let sub_tick = sub_tick % every_secs;
        let t0 = 1_000_000u64;
        let class = class_with(
            quota_of(0, budget_calls, 0),
            Some((every_secs, quota_of(0, replenish_amount, 0))),
        );
        let mut ledger = AgentQuotaLedger::open([2; 32], "world-b", "builder", class, t0);
        prop_assert!(ledger.charge(t0, quota_of(0, initial_spend, 0)).is_ok());

        // Backwards clock never panics and does not reduce spend.
        prop_assert_eq!(ledger.spend_at(t0 - 10).tool_calls, initial_spend);

        // Read-only spend_at matches mutating spend after `ticks` intervals.
        let t1 = t0 + ticks * every_secs + sub_tick;
        let expected = initial_spend.saturating_sub(ticks.saturating_mul(replenish_amount));
        prop_assert_eq!(ledger.spend_at(t1).tool_calls, expected);
        prop_assert_eq!(ledger.spend(t1).tool_calls, expected);
    }

    #[test]
    fn store_enforces_exclusive_checkout_generation_fencing_and_restore(
        agent_byte in 1u8..=250u8,
        spend_first in 1u64..20u64,
        spend_second in 1u64..20u64,
    ) {
        let key = [agent_byte; 32];
        let class = class_with(quota_of(0, 100, 0), None);
        let mut store = QuotaLedgerStore::new();

        // First open succeeds; second concurrent open is rejected with LedgerCheckedOut.
        let Ok(mut first) = store.open(key, "w1", "role-a", class.clone(), 100) else {
            return Err(TestCaseError::fail("expected first open to succeed"));
        };
        prop_assert!(store.is_checked_out(&key, "w1"));
        prop_assert_eq!(
            store.open(key, "w1", "role-a", class.clone(), 101),
            Err(LedgerCheckedOut {
                agent_key: key,
                world: "w1".to_owned(),
            })
        );
        prop_assert!(first.charge(101, quota_of(0, spend_first, 0)).is_ok());

        // Release clears checkout, allowing a new generation handle to open.
        prop_assert!(store.release(&key, "w1").is_some());
        prop_assert!(!store.is_checked_out(&key, "w1"));

        let Ok(mut second) = store.open(key, "w1", "role-a", class, 102) else {
            return Err(TestCaseError::fail("expected second open after release"));
        };
        prop_assert!(second.charge(102, quota_of(0, spend_second, 0)).is_ok());

        // Stale handle from generation 1 is ignored on close and cannot clear checkout.
        prop_assert!(!store.close(first));
        prop_assert!(store.is_checked_out(&key, "w1"));

        // Current generation handle closes cleanly and persists its spend.
        prop_assert!(store.close(second));
        prop_assert!(!store.is_checked_out(&key, "w1"));
        prop_assert_eq!(
            store.spend_for_agent(&key, "w1", 103).map(|q| q.tool_calls),
            Some(spend_second)
        );

        // Snapshot -> JSON -> restore preserves ledgers and leaves nothing checked out.
        let Ok(json) = serde_json::to_string(&store.ledgers()) else {
            return Err(TestCaseError::fail("expected ledgers JSON serialization"));
        };
        let Ok(decoded): Result<Vec<AgentQuotaLedger>, _> = serde_json::from_str(&json) else {
            return Err(TestCaseError::fail("expected ledgers JSON deserialization"));
        };
        let restored = QuotaLedgerStore::restore(decoded);
        prop_assert!(!restored.is_checked_out(&key, "w1"));
        prop_assert_eq!(
            restored.spend_for_agent(&key, "w1", 103).map(|q| q.tool_calls),
            Some(spend_second)
        );
    }
}
