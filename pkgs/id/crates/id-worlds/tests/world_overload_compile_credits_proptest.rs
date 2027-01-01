//! Property-based tests for `world::overload` and `compile_credits`
//! (`id-worlds` audit wave 45, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::compile_credits::{Admission, BucketLimits, CompileResult, CreditLedger, DAY_SECS};
use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadSignal,
};
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
};
use proptest::prelude::*;

fn arb_overload_level() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
    ]
}

fn hotness_report(band: HotnessBand, samples: usize) -> HotnessReport {
    let fired = if band == HotnessBand::Healthy {
        Vec::new()
    } else {
        vec![FiredSignal {
            signal: HotnessSignal::CommandRate,
            band,
        }]
    };
    HotnessReport {
        band,
        fired,
        samples,
    }
}

proptest! {
    #[test]
    fn overload_level_actions_monotone_and_serde_roundtrip(
        a in arb_overload_level(),
        b in arb_overload_level(),
    ) {
        let actions_a = a.actions();
        prop_assert_eq!(a.is_healthy(), !a.is_degraded());
        prop_assert_eq!(actions_a.any_active(), a.is_degraded());
        prop_assert_eq!(a.is_refusing_new_work(), actions_a.refuse_new_guest_work);
        prop_assert!(!a.as_str().is_empty());

        let json = serde_json::to_string(&a).expect("serialize OverloadLevel");
        let decoded: OverloadLevel =
            serde_json::from_str(&json).expect("deserialize OverloadLevel");
        prop_assert_eq!(decoded, a);

        if a <= b {
            let actions_b = b.actions();
            prop_assert!(
                !actions_a.coalesce_replaceable_presence || actions_b.coalesce_replaceable_presence
            );
            prop_assert!(!actions_a.bound_history || actions_b.bound_history);
            prop_assert!(!actions_a.refuse_new_guest_work || actions_b.refuse_new_guest_work);
        }
    }

    #[test]
    fn overload_controller_entry_hysteresis_and_recovery_window(
        queued_bytes in 1u64..1_000_000,
        short_samples in 0usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_samples in OVERLOAD_RECOVERY_WINDOW_SAMPLES..(OVERLOAD_RECOVERY_WINDOW_SAMPLES + 16),
    ) {
        let mut ctrl = OverloadController::default();
        let mut host_busy = HostCapacitySnapshot::default();
        host_busy.outbound.queued_bytes = queued_bytes;
        let host_clear = HostCapacitySnapshot::default();

        // Critical + live host outbound backlog escalates immediately to RefusingNewWork.
        let r1 = ctrl.observe(&hotness_report(HotnessBand::Critical, 1), &host_busy);
        prop_assert_eq!(r1.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(r1.level, OverloadLevel::RefusingNewWork);
        prop_assert!(r1.is_degraded());
        prop_assert!(r1.has_host_backlog());
        prop_assert!(r1.signals.contains(&OverloadSignal::HostOutboundBacklog));
        prop_assert!(ctrl.is_refusing_new_work());

        // Short healthy window without backlog cannot step down.
        let r2 = ctrl.observe(&hotness_report(HotnessBand::Healthy, short_samples), &host_clear);
        prop_assert_eq!(r2.level, OverloadLevel::RefusingNewWork);

        // Full healthy window WITH live backlog still cannot step down.
        let r3 = ctrl.observe(&hotness_report(HotnessBand::Healthy, full_samples), &host_busy);
        prop_assert_eq!(r3.level, OverloadLevel::RefusingNewWork);

        // Full healthy window with zero backlog recovers to Healthy.
        let r4 = ctrl.observe(&hotness_report(HotnessBand::Healthy, full_samples), &host_clear);
        prop_assert_eq!(r4.level, OverloadLevel::Healthy);
        prop_assert!(!r4.is_degraded());
        prop_assert!(!r4.has_host_backlog());
        prop_assert_eq!(r4.signal_count(), 0);
    }

    #[test]
    fn compile_result_credits_formula_and_monotonicity(
        cpu_a in 0u64..10_000_000,
        cpu_b in 0u64..10_000_000,
    ) {
        prop_assert_eq!(CompileResult::CacheHit.credits(), 0);

        let succ_a = CompileResult::Succeeded { cpu_ms: cpu_a }.credits();
        let fail_a = CompileResult::Failed { cpu_ms: cpu_a }.credits();
        prop_assert_eq!(succ_a, cpu_a.div_ceil(1000));
        prop_assert_eq!(fail_a, cpu_a.div_ceil(4000).max(1));

        let (lo, hi) = if cpu_a <= cpu_b { (cpu_a, cpu_b) } else { (cpu_b, cpu_a) };
        prop_assert!(
            CompileResult::Succeeded { cpu_ms: lo }.credits()
                <= CompileResult::Succeeded { cpu_ms: hi }.credits()
        , "expected the asserted condition to hold");
        prop_assert!(
            CompileResult::Failed { cpu_ms: lo }.credits()
                <= CompileResult::Failed { cpu_ms: hi }.credits()
        , "expected the asserted condition to hold");
    }

    #[test]
    fn credit_ledger_refill_cap_admission_and_admin_exemption(
        burst in 10u64..5_000,
        refill_per_day in 1u64..5_000,
        t0 in 1_000u64..1_000_000,
        dt in 0u64..(DAY_SECS * 4),
        cpu_ms in 1u64..50_000,
    ) {
        let mut ledger = CreditLedger::new();
        let limits = BucketLimits {
            burst,
            refill_per_day,
        };
        ledger.set_limits("alice", limits, t0);
        ledger.set_limits("admin", limits, t0);
        ledger.set_admin("admin");

        let cap_milli = i128::from(burst) * 1000;
        let bal_later = ledger.balance_milli("alice", t0.saturating_add(dt));
        prop_assert_eq!(bal_later, Some(cap_milli));

        // Full bucket admits any estimate up to burst immediately.
        prop_assert_eq!(ledger.admit("alice", burst, t0), Admission::Now);

        // Estimate strictly above burst waits until full when not yet full, or WhenFull/Now.
        let over_est = burst.saturating_add(1);
        let charge = ledger.charge("alice", CompileResult::Succeeded { cpu_ms }, t0);
        prop_assert!(charge.debited);
        prop_assert_eq!(charge.credits, CompileResult::Succeeded { cpu_ms }.credits());
        prop_assert_eq!(
            charge.balance_milli,
            cap_milli - i128::from(charge.credits) * 1000
        );
        prop_assert!(matches!(
            ledger.admit("alice", over_est, t0),
            Admission::WhenFull(_)
        ));

        // Admin is always admitted immediately and never debited.
        prop_assert_eq!(ledger.admit("admin", over_est, t0), Admission::Now);
        let admin_charge = ledger.charge("admin", CompileResult::Succeeded { cpu_ms }, t0);
        prop_assert!(!admin_charge.debited);
        prop_assert_eq!(admin_charge.credits, charge.credits);
    }
}
