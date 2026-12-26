//! Cross-module property-based tests for `agent_quota_ledger` and `account_quota`.
//!
//! Covers per-account fuel-rate window accounting, per-(agent, world) quota
//! ledger replenishment and charge refusal invariants, checkout generation
//! fencing on release/re-open, and JSON snapshot restoration
//! (`Refs #4403`, `Refs #25105`).

use std::time::{Duration, Instant};

use id_caps::account_quota::{AccountQuotas, FUEL_RATE_WINDOW, FuelRateBudget};
use id_caps::agent_quota_ledger::{AgentQuotaLedger, QuotaLedgerStore};
use id_caps::mcp_policy::Quota;
use id_caps::role_config::{QuotaClass, Replenishment};
use proptest::prelude::*;

fn arb_quota(max_val: u64) -> impl Strategy<Value = Quota> {
    (0u64..=max_val, 0u64..=max_val, 0u64..=max_val).prop_map(
        |(frames, tool_calls, program_invocations)| Quota {
            frames,
            tool_calls,
            program_invocations,
        },
    )
}

proptest! {
    #[test]
    fn account_quotas_validate_and_fuel_rate_window_invariants(
        max_worlds in 0u32..64,
        max_storage_bytes in 0u64..10_000,
        limit in 1u64..10_000,
        charge_a in 0u64..12_000,
        charge_b in 0u64..12_000,
    ) {
        let quotas = AccountQuotas {
            max_worlds,
            max_storage_bytes,
            max_fuel_per_second: limit,
        };
        let expected_ok = max_worlds > 0 && max_storage_bytes > 0;
        prop_assert_eq!(quotas.validate().is_ok(), expected_ok);

        let mut budget: FuelRateBudget = quotas.fuel_budget();
        let t0 = Instant::now();

        let admit_a = budget.would_admit(t0, charge_a);
        let res_a = budget.try_charge(t0, charge_a);
        prop_assert_eq!(res_a.is_ok(), admit_a);
        prop_assert!(budget.charged_in_window() <= budget.limit_per_second());

        if let Err(refusal) = res_a {
            prop_assert_eq!(refusal.limit_per_second, limit);
            prop_assert_eq!(refusal.remaining_in_window(), limit);
            prop_assert_eq!(refusal.deficit(), charge_a.saturating_sub(limit));
            prop_assert_eq!(refusal.exceeds_limit_alone(), charge_a > limit);
            prop_assert_eq!(budget.refusal_count(), 1);
            prop_assert_eq!(budget.total_charged(), 0);
        }

        let before_total = budget.total_charged();
        let before_window = budget.charged_in_window();
        let before_refusals = budget.refusal_count();
        let admit_b = budget.would_admit(t0, charge_b);
        let res_b = budget.try_charge(t0, charge_b);
        prop_assert_eq!(res_b.is_ok(), admit_b);
        prop_assert!(budget.charged_in_window() <= budget.limit_per_second());
        if res_b.is_err() {
            prop_assert_eq!(budget.total_charged(), before_total);
            prop_assert_eq!(budget.charged_in_window(), before_window);
            prop_assert_eq!(budget.refusal_count(), before_refusals + 1);
        }

        // After a full window elapses, remaining_at resets to full limit.
        let t1 = t0 + FUEL_RATE_WINDOW + Duration::from_millis(1);
        prop_assert_eq!(budget.remaining_at(t1), limit);
    }

    #[test]
    fn agent_quota_ledger_charge_can_admit_and_replenishment(
        agent_byte in any::<u8>(),
        budget in arb_quota(500),
        charge_q in arb_quota(600),
        regain in arb_quota(300),
        every_secs in 1u64..3600,
        t0 in 1_000u64..100_000,
        back_step in 1u64..500,
    ) {
        let agent_key = [agent_byte; 32];
        let class = QuotaClass {
            budget,
            replenishment: Some(Replenishment {
                every_secs,
                amount: regain,
            }),
        };
        let mut ledger = AgentQuotaLedger::open(agent_key, "world-a", "worker", class, t0);
        prop_assert_eq!(ledger.budget(), budget);
        prop_assert_eq!(ledger.spend_at(t0), Quota::zero());

        let expected_admit = ledger.can_admit(t0, charge_q);
        let res = ledger.charge(t0, charge_q);
        prop_assert_eq!(res.is_ok(), expected_admit);

        match res {
            Ok(()) => {
                prop_assert_eq!(ledger.spend_at(t0), charge_q);
                // Backwards clock regains nothing.
                let earlier = t0.saturating_sub(back_step);
                prop_assert_eq!(ledger.spend_at(earlier), charge_q);
                // Advancing by one full cadence regains `regain` saturating at 0.
                let after_tick = t0.saturating_add(every_secs);
                let expected_after = Quota {
                    frames: charge_q.frames.saturating_sub(regain.frames),
                    tool_calls: charge_q.tool_calls.saturating_sub(regain.tool_calls),
                    program_invocations: charge_q
                        .program_invocations
                        .saturating_sub(regain.program_invocations),
                };
                prop_assert_eq!(ledger.spend_at(after_tick), expected_after);
            }
            Err(exhaustion) => {
                prop_assert_eq!(ledger.spend_at(t0), Quota::zero());
                prop_assert!(!exhaustion.axis.is_empty());
                prop_assert_eq!(exhaustion.replenishes_at, Some(t0.saturating_add(every_secs)));
            }
        }
    }

    #[test]
    fn quota_ledger_store_checkout_generation_and_release_fencing(
        agent_byte in any::<u8>(),
        frames_budget in 10u64..500,
        spend_new in 1u64..10,
        t0 in 100u64..10_000,
    ) {
        let agent_key = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: frames_budget,
                tool_calls: frames_budget,
                program_invocations: frames_budget,
            },
            replenishment: None,
        };

        let mut store = QuotaLedgerStore::new();
        let Ok(stale_handle) = store.open(agent_key, "w1", "role-a", class, t0) else {
            return Err(TestCaseError::fail("initial store.open must succeed"));
        };
        prop_assert!(store.is_checked_out(&agent_key, "w1"));

        // Second open while checked out must fail closed.
        let dup = store.open(agent_key, "w1", "role-a", class, t0);
        prop_assert!(dup.is_err());

        // Release clears checkout and allows a new generation to open.
        prop_assert!(store.release(&agent_key, "w1").is_some());
        prop_assert!(!store.is_checked_out(&agent_key, "w1"));

        let Ok(mut current_handle) = store.open(agent_key, "w1", "role-b", class, t0 + 1) else {
            return Err(TestCaseError::fail("re-open after release must succeed"));
        };
        let charge_ok = current_handle.charge(
            t0 + 1,
            Quota {
                frames: spend_new,
                tool_calls: 0,
                program_invocations: 0,
            },
        );
        prop_assert!(charge_ok.is_ok());

        // Closing the stale handle is ignored and must not clear the active checkout.
        prop_assert!(!store.close(stale_handle));
        prop_assert!(store.is_checked_out(&agent_key, "w1"));

        // Closing the current handle succeeds and persists its spend.
        prop_assert!(store.close(current_handle));
        prop_assert!(!store.is_checked_out(&agent_key, "w1"));
        prop_assert_eq!(
            store.spend_for_agent(&agent_key, "w1", t0 + 2),
            Some(Quota {
                frames: spend_new,
                tool_calls: 0,
                program_invocations: 0,
            })
        );
    }

    #[test]
    fn ledger_serde_json_round_trip_and_store_restore(
        agent_byte in any::<u8>(),
        frames in 0u64..100,
        tool_calls in 0u64..100,
        t0 in 10u64..10_000,
    ) {
        let agent_key = [agent_byte; 32];
        let class = QuotaClass {
            budget: Quota {
                frames: 200,
                tool_calls: 200,
                program_invocations: 200,
            },
            replenishment: None,
        };
        let mut ledger = AgentQuotaLedger::open(agent_key, "world-serde", "ops", class, t0);
        let q = Quota {
            frames,
            tool_calls,
            program_invocations: 0,
        };
        prop_assert!(ledger.charge(t0, q).is_ok());

        let Ok(encoded) = serde_json::to_string(&ledger) else {
            return Err(TestCaseError::fail("AgentQuotaLedger must serialize"));
        };
        let Ok(decoded) = serde_json::from_str::<AgentQuotaLedger>(&encoded) else {
            return Err(TestCaseError::fail("AgentQuotaLedger must deserialize"));
        };
        prop_assert_eq!(decoded.agent_key(), &agent_key);
        prop_assert_eq!(decoded.world(), "world-serde");
        prop_assert_eq!(decoded.role(), "ops");
        prop_assert_eq!(decoded.spend_at(t0), q);

        let restored = QuotaLedgerStore::restore(vec![decoded]);
        prop_assert_eq!(restored.spend_for_agent(&agent_key, "world-serde", t0), Some(q));
        let by_role = restored.spend_by_role(t0);
        prop_assert_eq!(by_role.get("ops"), Some(&q));
    }
}
