//! Property-based invariant tests for `id_worlds::compile_credits` (Wave 223, Refs #20785).

use id_worlds::compile_credits::{Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS};
use proptest::prelude::*;

fn author_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

proptest! {
    #[test]
    fn compile_result_pricing_bounds_and_monotonicity(
        a in any::<u64>(),
        b in any::<u64>(),
    ) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };

        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);

        let succ_lo = CompileResult::Succeeded { cpu_ms: lo }.credits();
        let succ_hi = CompileResult::Succeeded { cpu_ms: hi }.credits();
        prop_assert_eq!(succ_lo, lo.div_ceil(1000));
        prop_assert_eq!(succ_hi, hi.div_ceil(1000));
        prop_assert!(succ_lo <= succ_hi);

        let fail_lo = CompileResult::Failed { cpu_ms: lo }.credits();
        let fail_hi = CompileResult::Failed { cpu_ms: hi }.credits();
        prop_assert!(fail_lo >= 1);
        prop_assert!(fail_hi >= 1);
        prop_assert_eq!(fail_lo, lo.div_ceil(4000).max(1));
        prop_assert_eq!(fail_hi, hi.div_ceil(4000).max(1));
        prop_assert!(fail_lo <= fail_hi);

        // Failed compiles never cost more than a successful compile of >= 1s CPU time.
        if lo >= 1000 {
            prop_assert!(fail_lo <= succ_lo);
        }
        if hi >= 1000 {
            prop_assert!(fail_hi <= succ_hi);
        }
    }

    #[test]
    fn bucket_refill_is_bounded_monotonic_and_caps_at_burst(
        author in author_name(),
        burst in 1u64..=10_000,
        new_burst in 1u64..=10_000,
        refill_per_day in 1u64..=100_000,
        t0 in 0u64..=10_000_000,
        cpu_ms in 0u64..=20_000_000,
        dt1 in 0u64..=(DAY_SECS * 2),
        dt2 in 0u64..=(DAY_SECS * 2),
    ) {
        let mut ledger = CreditLedger::new();
        let limits = BucketLimits {
            burst,
            refill_per_day,
        };
        ledger.set_limits(author.clone(), limits, t0);

        let cap_milli = i128::from(burst) * 1000;
        prop_assert_eq!(ledger.balance_milli(&author, t0), Some(cap_milli));

        let result = CompileResult::Succeeded { cpu_ms };
        let charge = ledger.charge(&author, result, t0);
        prop_assert_eq!(charge.author.as_str(), author.as_str());
        prop_assert_eq!(charge.credits, result.credits());
        prop_assert!(charge.debited);
        let expected_after = cap_milli - i128::from(result.credits()) * 1000;
        prop_assert_eq!(charge.balance_milli, expected_after);

        let t1 = t0 + dt1;
        let t2 = t1 + dt2;
        let Some(b0) = ledger.balance_milli(&author, t0) else {
            prop_assert!(false, "configured author must have a balance at t0");
            return Ok(());
        };
        let Some(b1) = ledger.balance_milli(&author, t1) else {
            prop_assert!(false, "configured author must have a balance at t1");
            return Ok(());
        };
        let Some(b2) = ledger.balance_milli(&author, t2) else {
            prop_assert!(false, "configured author must have a balance at t2");
            return Ok(());
        };

        prop_assert!(b0 <= b1);
        prop_assert!(b1 <= b2);
        prop_assert!(b2 <= cap_milli);

        // Updating limits retains current balance, capped at new_burst.
        ledger.set_limits(
            author.clone(),
            BucketLimits {
                burst: new_burst,
                refill_per_day,
            },
            t2,
        );
        let new_cap_milli = i128::from(new_burst) * 1000;
        prop_assert_eq!(ledger.balance_milli(&author, t2), Some(b2.min(new_cap_milli)));
    }

    #[test]
    fn admit_timestamp_actually_covers_estimate_and_never_refuses(
        author in author_name(),
        burst in 1u64..=5_000,
        refill_per_day in 1u64..=50_000,
        t0 in 0u64..=10_000_000,
        drain_cpu_ms in 0u64..=10_000_000,
        estimate in 0u64..=8_000,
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
        let _ = ledger.charge(&author, CompileResult::Succeeded { cpu_ms: drain_cpu_ms }, t0);

        let cap_milli = i128::from(burst) * 1000;
        let need_milli = i128::from(estimate) * 1000;
        let Some(have_now) = ledger.balance_milli(&author, t0) else {
            prop_assert!(false, "configured author must have a balance");
            return Ok(());
        };

        match ledger.admit(&author, estimate, t0) {
            Admission::Now => {
                prop_assert!(estimate <= burst);
                prop_assert!(have_now >= need_milli);
            }
            Admission::At(at) => {
                prop_assert!(estimate <= burst);
                prop_assert!(at > t0);
                prop_assert!(have_now < need_milli);
                let Some(have_at) = ledger.balance_milli(&author, at) else {
                    prop_assert!(false, "configured author must have a balance at admission time");
                    return Ok(());
                };
                prop_assert!(have_at >= need_milli);
                prop_assert_eq!(ledger.admit(&author, estimate, at), Admission::Now);
            }
            Admission::WhenFull(full_at) => {
                prop_assert!(estimate > burst);
                prop_assert!(full_at >= t0);
                let Some(have_full) = ledger.balance_milli(&author, full_at) else {
                    prop_assert!(false, "configured author must have a balance at full time");
                    return Ok(());
                };
                prop_assert_eq!(have_full, cap_milli);
            }
        }
    }

    #[test]
    fn admin_and_unconfigured_author_isolation_invariants(
        admin in author_name(),
        regular in author_name(),
        unconfigured in author_name(),
        burst in 1u64..=1_000,
        refill_per_day in 0u64..=10_000,
        t0 in 0u64..=10_000_000,
        cpu_ms in 0u64..=5_000_000,
        estimate in any::<u64>(),
    ) {
        prop_assume!(admin != regular && regular != unconfigured && admin != unconfigured);

        let mut ledger = CreditLedger::new();
        ledger.set_admin(admin.clone());
        ledger.set_limits(
            regular.clone(),
            BucketLimits {
                burst,
                refill_per_day,
            },
            t0,
        );

        // Admin is always admitted immediately and never debited.
        prop_assert_eq!(ledger.admit(&admin, estimate, t0), Admission::Now);
        let admin_result = CompileResult::Succeeded { cpu_ms };
        let admin_charge = ledger.charge(&admin, admin_result, t0);
        prop_assert!(!admin_charge.debited);
        prop_assert_eq!(admin_charge.credits, admin_result.credits());
        prop_assert_eq!(admin_charge.balance_milli, 0);
        prop_assert_eq!(ledger.admit(&admin, estimate, t0), Admission::Now);

        // Unconfigured non-admin has no balance, waits until u64::MAX, and is never debited.
        prop_assert_eq!(ledger.balance_milli(&unconfigured, t0), None);
        prop_assert_eq!(
            ledger.admit(&unconfigured, estimate, t0),
            Admission::WhenFull(u64::MAX)
        );
        let unconf_result = CompileResult::Failed { cpu_ms };
        let unconf_charge = ledger.charge(&unconfigured, unconf_result, t0);
        prop_assert!(!unconf_charge.debited);
        prop_assert_eq!(unconf_charge.credits, unconf_result.credits());
        prop_assert_eq!(unconf_charge.balance_milli, 0);
        prop_assert_eq!(ledger.balance_milli(&unconfigured, t0), None);

        // Regular author's bucket is untouched by admin and unconfigured charges.
        prop_assert_eq!(
            ledger.balance_milli(&regular, t0),
            Some(i128::from(burst) * 1000)
        );
    }
}
