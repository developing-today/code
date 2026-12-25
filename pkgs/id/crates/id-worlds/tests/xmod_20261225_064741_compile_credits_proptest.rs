//! Property-based tests for `id_worlds::compile_credits` pricing, token-bucket
//! refill/cap bounds, admission scheduling, negative-debt recovery, and admin metering.

use id_worlds::compile_credits::{
    Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn prop_compile_result_pricing_monotonic_and_bounded(cpu_ms in 0u64..=10_000_000u64) {
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);

        let succ = CompileResult::Succeeded { cpu_ms }.credits();
        prop_assert_eq!(succ, cpu_ms.div_ceil(1000));
        if cpu_ms == 0 {
            prop_assert_eq!(succ, 0);
        } else {
            prop_assert!(succ >= 1);
            prop_assert!(succ * 1000 >= cpu_ms);
            prop_assert!((succ - 1) * 1000 < cpu_ms);
        }

        let fail = CompileResult::Failed { cpu_ms }.credits();
        prop_assert!(fail >= 1);
        let expected_fail = cpu_ms.div_ceil(4000).max(1);
        prop_assert_eq!(fail, expected_fail);
        if cpu_ms > 0 {
            prop_assert!(fail <= succ);
        }
    }

    #[test]
    fn prop_bucket_refill_is_monotonic_and_capped_at_burst(
        burst in 1u64..=500u64,
        refill_per_day in 1u64..=5_000u64,
        t0 in 1_000u64..=1_000_000u64,
        charge_cpu_ms in 0u64..=600_000u64,
        dt1 in 0u64..=DAY_SECS,
        dt2 in 0u64..=DAY_SECS,
    ) {
        let mut ledger = CreditLedger::new();
        let limits = BucketLimits { burst, refill_per_day };
        ledger.set_limits("alice", limits, t0);

        let cap = i128::from(burst) * 1000;
        prop_assert_eq!(ledger.balance_milli("alice", t0), Some(cap));

        let rec = ledger.charge("alice", CompileResult::Succeeded { cpu_ms: charge_cpu_ms }, t0);
        prop_assert!(rec.debited);
        prop_assert_eq!(rec.author, "alice");
        prop_assert_eq!(rec.credits, charge_cpu_ms.div_ceil(1000));
        prop_assert_eq!(rec.balance_milli, cap - i128::from(rec.credits) * 1000);

        let t1 = t0.saturating_add(dt1);
        let t2 = t1.saturating_add(dt2);
        let Some(b0) = ledger.balance_milli("alice", t0) else {
            return Err(TestCaseError::fail("missing balance at t0"));
        };
        let Some(b1) = ledger.balance_milli("alice", t1) else {
            return Err(TestCaseError::fail("missing balance at t1"));
        };
        let Some(b2) = ledger.balance_milli("alice", t2) else {
            return Err(TestCaseError::fail("missing balance at t2"));
        };

        prop_assert!(b0 <= b1);
        prop_assert!(b1 <= b2);
        prop_assert!(b2 <= cap);
    }

    #[test]
    fn prop_admit_schedule_covers_estimate_at_returned_second(
        burst in 1u64..=200u64,
        refill_per_day in 1u64..=2_000u64,
        t0 in 10_000u64..=1_000_000u64,
        drain_credits in 1u64..=400u64,
        estimate in 0u64..=300u64,
    ) {
        let mut ledger = CreditLedger::new();
        ledger.set_limits("bob", BucketLimits { burst, refill_per_day }, t0);
        let _ = ledger.charge(
            "bob",
            CompileResult::Succeeded { cpu_ms: drain_credits.saturating_mul(1000) },
            t0,
        );

        let admission = ledger.admit("bob", estimate, t0);
        let cap = i128::from(burst) * 1000;
        let need = i128::from(estimate) * 1000;

        match admission {
            Admission::Now => {
                prop_assert!(need <= cap);
                let Some(bal) = ledger.balance_milli("bob", t0) else {
                    return Err(TestCaseError::fail("missing balance"));
                };
                prop_assert!(bal >= need);
            }
            Admission::At(at) => {
                prop_assert!(need <= cap);
                prop_assert!(at > t0);
                let Some(bal_at) = ledger.balance_milli("bob", at) else {
                    return Err(TestCaseError::fail("missing balance at scheduled second"));
                };
                prop_assert!(bal_at >= need);
                let Some(bal_prev) = ledger.balance_milli("bob", at - 1) else {
                    return Err(TestCaseError::fail("missing balance at previous second"));
                };
                prop_assert!(bal_prev < need);
            }
            Admission::WhenFull(full_at) => {
                prop_assert!(need > cap);
                let Some(bal_full) = ledger.balance_milli("bob", full_at) else {
                    return Err(TestCaseError::fail("missing balance at full_at"));
                };
                prop_assert_eq!(bal_full, cap);
            }
        }
    }

    #[test]
    fn prop_admin_and_unconfigured_author_semantics(
        estimate in 0u64..=10_000u64,
        cpu_ms in 0u64..=100_000u64,
        now in 0u64..=1_000_000u64,
    ) {
        let mut ledger = CreditLedger::new();

        // Unconfigured non-admin waits indefinitely and is not debited.
        prop_assert_eq!(ledger.balance_milli("unknown", now), None);
        prop_assert_eq!(ledger.admit("unknown", estimate, now), Admission::WhenFull(u64::MAX));
        let uncfg = ledger.charge("unknown", CompileResult::Succeeded { cpu_ms }, now);
        prop_assert!(!uncfg.debited);
        prop_assert_eq!(uncfg.balance_milli, 0);
        prop_assert_eq!(uncfg.credits, cpu_ms.div_ceil(1000));

        // Admin is always admitted immediately and metered without debit.
        ledger.set_admin("house");
        prop_assert_eq!(ledger.admit("house", estimate, now), Admission::Now);
        let admin_rec = ledger.charge("house", CompileResult::Failed { cpu_ms }, now);
        prop_assert!(!admin_rec.debited);
        prop_assert_eq!(admin_rec.balance_milli, 0);
        prop_assert_eq!(admin_rec.credits, cpu_ms.div_ceil(4000).max(1));
    }
}
