//! Property-based tests for [`id_worlds::world::overload`]
//! (audited in Wave 98, Refs #20785).

use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal, OutboundSnapshot,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn band_strategy() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn level_strategy() -> impl Strategy<Value = OverloadLevel> {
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
            signal: HotnessSignal::CommandLatency,
            band,
        }]
    };
    HotnessReport {
        band,
        fired,
        samples,
    }
}

fn host_snapshot(
    queued_bytes: u64,
    queued_frames: u64,
    oldest_age_ms: u64,
) -> HostCapacitySnapshot {
    HostCapacitySnapshot {
        outbound: OutboundSnapshot {
            queued_bytes,
            queued_frames,
            ..OutboundSnapshot::default()
        },
        oldest_session_queued_age_ms: oldest_age_ms,
        ..HostCapacitySnapshot::default()
    }
}

proptest! {
    #[test]
    fn overload_actions_are_monotonic_across_ladder_and_match_predicates(
        a in level_strategy(),
        b in level_strategy(),
    ) {
        let act_a = a.actions();
        let act_b = b.actions();
        if a <= b {
            prop_assert!(act_a.coalesce_replaceable_presence <= act_b.coalesce_replaceable_presence);
            prop_assert!(act_a.bound_history <= act_b.bound_history);
            prop_assert!(act_a.refuse_new_guest_work <= act_b.refuse_new_guest_work);
        }
        prop_assert_eq!(a.is_healthy(), !a.is_degraded());
        prop_assert_eq!(a.is_degraded(), act_a.any_active());
        prop_assert_eq!(a.is_refusing_new_work(), act_a.refuse_new_guest_work);
        prop_assert!(!a.as_str().is_empty());
    }

    #[test]
    fn critical_plus_any_host_backlog_escalates_to_refusing_new_work(
        samples in 0_usize..24_usize,
        queued_bytes in 0_u64..1_024_u64,
        queued_frames in 0_u64..64_u64,
        oldest_age_ms in 0_u64..5_000_u64,
    ) {
        let mut controller = OverloadController::default();
        let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
        let report = controller.observe(
            &hotness_report(HotnessBand::Critical, samples),
            &host_snapshot(queued_bytes, queued_frames, oldest_age_ms),
        );
        prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(report.hotness_samples, samples);
        prop_assert_eq!(report.has_host_backlog(), has_backlog);
        if has_backlog {
            prop_assert_eq!(report.level, OverloadLevel::RefusingNewWork);
            prop_assert!(controller.is_refusing_new_work());
            prop_assert!(report.signals.contains(&OverloadSignal::HostOutboundBacklog));
        } else {
            prop_assert_eq!(report.level, OverloadLevel::Critical);
            prop_assert!(!controller.is_refusing_new_work());
        }
    }

    #[test]
    fn recovery_holds_level_until_full_healthy_window_with_zero_backlog(
        initial_band in prop_oneof![Just(HotnessBand::Warning), Just(HotnessBand::Critical)],
        initial_backlog in any::<bool>(),
        short_samples in 0_usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_samples in OVERLOAD_RECOVERY_WINDOW_SAMPLES..24_usize,
    ) {
        let mut controller = OverloadController::default();
        let init_host = if initial_backlog {
            host_snapshot(64, 1, 10)
        } else {
            HostCapacitySnapshot::default()
        };
        let entered = controller.observe(&hotness_report(initial_band, 1), &init_host);
        prop_assert!(entered.is_degraded());

        // Short healthy window without backlog cannot step down.
        let held_short = controller.observe(
            &hotness_report(HotnessBand::Healthy, short_samples),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(held_short.level, entered.level);

        // Full healthy window WITH live backlog still cannot step down.
        let held_backlog = controller.observe(
            &hotness_report(HotnessBand::Healthy, full_samples),
            &host_snapshot(0, 1, 0),
        );
        prop_assert_eq!(held_backlog.level, entered.level);

        // Full healthy window with zero backlog recovers cleanly to Healthy.
        let recovered = controller.observe(
            &hotness_report(HotnessBand::Healthy, full_samples),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(recovered.level, OverloadLevel::Healthy);
        prop_assert!(!controller.is_degraded());
        prop_assert_eq!(recovered.signal_count(), 0);
    }

    #[test]
    fn overload_report_round_trips_through_json(
        band in band_strategy(),
        samples in 0_usize..32_usize,
        has_backlog in any::<bool>(),
    ) {
        let mut controller = OverloadController::default();
        let host = if has_backlog {
            host_snapshot(128, 2, 50)
        } else {
            HostCapacitySnapshot::default()
        };
        let report = controller.observe(&hotness_report(band, samples), &host);
        prop_assert_eq!(controller.report_ref(), &report);
        prop_assert_eq!(&controller.report(), &report);

        let Ok(json) = serde_json::to_string(&report) else {
            return Err(TestCaseError::fail("OverloadReport serialization failed"));
        };
        let Ok(back) = serde_json::from_str::<OverloadReport>(&json) else {
            return Err(TestCaseError::fail("OverloadReport deserialization failed"));
        };
        prop_assert_eq!(back, report);
    }
}
