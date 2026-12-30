//! Property-based audit tests for `id_worlds::compile_credits`
//! (`pkgs/id/crates/id-worlds/src/compile_credits.rs`, Refs #20785).
//!
//! Exercises `CompileResult::credits` pricing laws, admin and unconfigured
//! author invariants, token-bucket debit/refill/admission consistency, and
//! `set_limits` burst capping.

#![allow(missing_docs)]

use id_worlds::compile_credits::{
    Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS,
};
use proptest::prelude::*;

fn arb_author() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,12}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// `CompileResult::credits` is 0 on cache hit, ceiling CPU-seconds on
    /// success, at least 1 and never exceeding success (for cpu_ms > 0) on failure,
    /// and monotonic in `cpu_ms`.
    #[test]
    fn compile_result_pricing_bounds_and_monotonicity(
        ms_a in any::<u64>(),
        ms_b in any::<u64>(),
    ) {
        prop_assert_eq!(DAY_SECS, 86_400);
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);

        let lo = ms_a.min(ms_b);
        let hi = ms_a.max(ms_b);
        let succ_lo = CompileResult::Succeeded { cpu_ms: lo }.credits();
        let succ_hi = CompileResult::Succeeded { cpu_ms: hi }.credits();
        let fail_lo = CompileResult::Failed { cpu_ms: lo }.credits();
        let fail_hi = CompileResult::Failed { cpu_ms: hi }.credits();

        prop_assert_eq!(succ_lo, lo.div_ceil(1000));
        prop_assert!(succ_lo <= succ_hi);
        prop_assert!(fail_lo >= 1);
        prop_assert!(fail_lo <= fail_hi);
        prop_assert!(fail_hi <= succ_hi.max(1));
    }

    /// Admins are always admitted immediately and never debited; unconfigured
    /// non-admin authors have `None` balance, `WhenFull(u64::MAX)` admission,
    /// and non-debited zero-balance charges.
    #[test]
    fn admin_and_unconfigured_author_invariants(
        admin in arb_author(),
        guest in arb_author(),
        estimate in any::<u64>(),
        cpu_ms in 0_u64..=120_000_u64,
        now in 0_u64..=2_000_000_000_u64,
    ) {
        prop_assume!(admin != guest);
        let mut ledger = CreditLedger::new();
        ledger.set_admin(admin.clone());

        prop_assert_eq!(ledger.admit(&admin, estimate, now), Admission::Now);
        let admin_charge = ledger.charge(&admin, CompileResult::Succeeded { cpu_ms }, now);
        prop_assert_eq!(admin_charge.author, admin);
        prop_assert_eq!(admin_charge.credits, CompileResult::Succeeded { cpu_ms }.credits());
        prop_assert!(!admin_charge.debited);
        prop_assert_eq!(admin_charge.balance_milli, 0);

        prop_assert_eq!(ledger.balance_milli(&guest, now), None);
        prop_assert_eq!(ledger.admit(&guest, estimate, now), Admission::WhenFull(u64::MAX));
        let guest_charge = ledger.charge(&guest, CompileResult::Failed { cpu_ms }, now);
        prop_assert_eq!(guest_charge.author, guest);
        prop_assert!(!guest_charge.debited);
        prop_assert_eq!(guest_charge.balance_milli, 0);
    }

    /// After a debit, `admit` returns `Now` iff current balance covers `estimate`,
    /// `At(t)` where `balance_milli(author, t)` covers `estimate` and `admit` at `t`
    /// is `Now`, or `WhenFull(t_full)` when `estimate > burst` where the bucket is
    /// full at `t_full`.
    #[test]
    fn bucket_debit_refill_and_admission_consistency(
        author in arb_author(),
        burst in 1_u64..=500_u64,
        refill_per_day in 1_u64..=50_000_u64,
        charge_ms in 0_u64..=800_000_u64,
        estimate in 0_u64..=700_u64,
        t0 in 1_000_u64..=1_000_000_000_u64,
    ) {
        let mut ledger = CreditLedger::new();
        ledger.set_limits(
            author.clone(),
            BucketLimits {
                burst,
                refill_per_day,
            },
            t0,
        );
        prop_assert_eq!(ledger.balance_milli(&author, t0), Some(i128::from(burst) * 1000));

        let charge = ledger.charge(&author, CompileResult::Succeeded { cpu_ms: charge_ms }, t0);
        prop_assert!(charge.debited);
        let expected_bal = i128::from(burst) * 1000 - i128::from(charge.credits) * 1000;
        prop_assert_eq!(charge.balance_milli, expected_bal);
        prop_assert_eq!(ledger.balance_milli(&author, t0), Some(expected_bal));

        let need = i128::from(estimate) * 1000;
        let cap = i128::from(burst) * 1000;
        match ledger.admit(&author, estimate, t0) {
            Admission::Now => {
                prop_assert!(estimate <= burst);
                prop_assert!(expected_bal >= need);
            }
            Admission::At(t_ready) => {
                prop_assert!(t_ready > t0);
                prop_assert!(estimate <= burst);
                let bal_ready = ledger
                    .balance_milli(&author, t_ready)
                    .ok_or_else(|| TestCaseError::fail("missing bucket at t_ready"))?;
                prop_assert!(bal_ready >= need);
                prop_assert_eq!(ledger.admit(&author, estimate, t_ready), Admission::Now);
            }
            Admission::WhenFull(t_full) => {
                prop_assert!(estimate > burst);
                prop_assert!(t_full >= t0);
                let bal_full = ledger
                    .balance_milli(&author, t_full)
                    .ok_or_else(|| TestCaseError::fail("missing bucket at t_full"))?;
                prop_assert_eq!(bal_full, cap);
            }
        }
    }

    /// Lowering `burst` via `set_limits` immediately caps the balance at the new
    /// burst, and refilling over any forward elapsed window never exceeds `burst`.
    #[test]
    fn set_limits_caps_balance_and_refill_never_exceeds_burst(
        author in arb_author(),
        burst1 in 10_u64..=500_u64,
        burst2 in 0_u64..=500_u64,
        refill_per_day in 0_u64..=50_000_u64,
        t0 in 1_000_u64..=1_000_000_000_u64,
        dt in 0_u64..=10_000_000_u64,
    ) {
        let mut ledger = CreditLedger::new();
        ledger.set_limits(
            author.clone(),
            BucketLimits {
                burst: burst1,
                refill_per_day,
            },
            t0,
        );
        ledger.set_limits(
            author.clone(),
            BucketLimits {
                burst: burst2,
                refill_per_day,
            },
            t0,
        );
        let after_cap = ledger
            .balance_milli(&author, t0)
            .ok_or_else(|| TestCaseError::fail("missing bucket after set_limits"))?;
        prop_assert_eq!(after_cap, i128::from(burst1.min(burst2)) * 1000);

        let future = t0.saturating_add(dt);
        let refilled = ledger
            .balance_milli(&author, future)
            .ok_or_else(|| TestCaseError::fail("missing bucket at future"))?;
        prop_assert!(refilled <= i128::from(burst2) * 1000);
        prop_assert!(refilled >= after_cap);
    }
}
