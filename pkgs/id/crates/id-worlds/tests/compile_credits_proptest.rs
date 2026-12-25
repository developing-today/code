//! Property-based tests for `id_worlds::compile_credits`.
//!
//! Covers `CompileResult::credits` pricing/floor/monotonicity invariants,
//! token-bucket refill caps, `CreditLedger::admit` exact wait-second
//! consistency, `CacheHit` zero-cost neutrality, overrun debt preservation
//! across limit updates, and admin metering without debit or delay.

use id_worlds::compile_credits::{
    Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn compile_result_credits_pricing_floor_and_monotonicity(
        a_ms in any::<u64>(),
        b_ms in any::<u64>(),
    ) {
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);

        let (lo, hi) = if a_ms <= b_ms { (a_ms, b_ms) } else { (b_ms, a_ms) };
        let succ_lo = CompileResult::Succeeded { cpu_ms: lo }.credits();
        let succ_hi = CompileResult::Succeeded { cpu_ms: hi }.credits();
        prop_assert!(succ_lo <= succ_hi);
        prop_assert_eq!(succ_lo, lo.div_ceil(1000));

        let fail_lo = CompileResult::Failed { cpu_ms: lo }.credits();
        let fail_hi = CompileResult::Failed { cpu_ms: hi }.credits();
        prop_assert!(fail_lo >= 1);
        prop_assert!(fail_lo <= fail_hi);
        prop_assert!(fail_lo <= succ_lo.max(1));
    }

    #[test]
    fn admit_wait_second_is_exact_and_balance_never_exceeds_burst(
        burst in 1u64..1_000u64,
        refill_per_day in 1u64..1_000_000u64,
        t0 in 0u64..1_000_000u64,
        dt in 0u64..100_000u64,
        cpu_ms in 0u64..2_000_000u64,
        estimate in 0u64..1_500u64,
    ) {
        let mut ledger = CreditLedger::new();
        let limits = BucketLimits {
            burst,
            refill_per_day,
        };
        ledger.set_limits("alice", limits, t0);

        let cap_milli = i128::from(burst) * 1000;
        prop_assert_eq!(ledger.balance_milli("alice", t0), Some(cap_milli));

        // Charge a compile at t0, then advance to t1.
        let charge = ledger.charge("alice", CompileResult::Succeeded { cpu_ms }, t0);
        prop_assert!(charge.debited);
        prop_assert_eq!(charge.credits, cpu_ms.div_ceil(1000));

        let t1 = t0.saturating_add(dt);
        let Some(bal_t1) = ledger.balance_milli("alice", t1) else {
            return Err(TestCaseError::fail("balance missing for configured author"));
        };
        prop_assert!(bal_t1 <= cap_milli);

        // Cache hit does not alter balance at t1.
        let hit = ledger.charge("alice", CompileResult::CacheHit, t1);
        prop_assert_eq!(hit.credits, 0);
        prop_assert_eq!(ledger.balance_milli("alice", t1), Some(bal_t1));

        match ledger.admit("alice", estimate, t1) {
            Admission::Now => {
                prop_assert!(estimate <= burst);
                prop_assert!(bal_t1 >= i128::from(estimate) * 1000);
            }
            Admission::At(ready_at) => {
                prop_assert!(estimate <= burst);
                prop_assert!(ready_at > t1);
                prop_assert_eq!(ledger.admit("alice", estimate, ready_at), Admission::Now);
                prop_assert_ne!(
                    ledger.admit("alice", estimate, ready_at - 1),
                    Admission::Now
                );
            }
            Admission::WhenFull(full_at) => {
                prop_assert!(estimate > burst);
                prop_assert!(full_at >= t1);
                prop_assert_eq!(ledger.balance_milli("alice", full_at), Some(cap_milli));
                if full_at > t1 {
                    let Some(prev) = ledger.balance_milli("alice", full_at - 1) else {
                        return Err(TestCaseError::fail("missing balance"));
                    };
                    prop_assert!(prev < cap_milli);
                }
            }
        }
    }

    #[test]
    fn admin_never_debited_and_limit_changes_preserve_debt_and_cap_surplus(
        burst_a in 1u64..500u64,
        burst_b in 1u64..500u64,
        refill_per_day in 0u64..DAY_SECS,
        overrun_credits in 1u64..500u64,
        estimate in any::<u64>(),
    ) {
        let mut ledger = CreditLedger::new();
        ledger.set_admin("ops-admin");
        prop_assert_eq!(ledger.admit("ops-admin", estimate, 100), Admission::Now);
        let admin_charge = ledger.charge(
            "ops-admin",
            CompileResult::Succeeded {
                cpu_ms: overrun_credits * 1000,
            },
            100,
        );
        prop_assert!(!admin_charge.debited);
        prop_assert_eq!(admin_charge.credits, overrun_credits);
        prop_assert_eq!(admin_charge.balance_milli, 0);

        // Unconfigured non-admin waits forever.
        prop_assert_eq!(
            ledger.admit("unknown", estimate, 100),
            Admission::WhenFull(u64::MAX)
        );

        // Overrun creates negative balance that is preserved when limits change.
        ledger.set_limits(
            "bob",
            BucketLimits {
                burst: burst_a,
                refill_per_day,
            },
            100,
        );
        let total_spend = burst_a + overrun_credits;
        let _ = ledger.charge(
            "bob",
            CompileResult::Succeeded {
                cpu_ms: total_spend * 1000,
            },
            100,
        );
        let expected_debt = -i128::from(overrun_credits) * 1000;
        prop_assert_eq!(ledger.balance_milli("bob", 100), Some(expected_debt));

        ledger.set_limits(
            "bob",
            BucketLimits {
                burst: burst_b,
                refill_per_day,
            },
            100,
        );
        prop_assert_eq!(ledger.balance_milli("bob", 100), Some(expected_debt));
    }
}
