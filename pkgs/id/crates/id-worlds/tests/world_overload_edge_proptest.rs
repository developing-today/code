//! Edge property-based tests for `id_worlds::world::overload`.

use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal, OutboundSnapshot,
};
use proptest::prelude::*;

fn overload_level_strategy() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
    ]
}

fn hotness_band_strategy() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn make_hotness(band: HotnessBand, samples: usize) -> HotnessReport {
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

fn make_host(queued_bytes: u64, queued_frames: u64, oldest_age_ms: u64) -> HostCapacitySnapshot {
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
    fn overload_level_actions_monotonic_and_serde_roundtrip(level in overload_level_strategy()) {
        prop_assert_eq!(OverloadLevel::default(), OverloadLevel::Healthy);
        prop_assert_eq!(level.is_healthy(), !level.is_degraded());

        let actions = level.actions();
        prop_assert_eq!(actions.any_active(), level.is_degraded());
        prop_assert_eq!(actions.refuse_new_guest_work, level.is_refusing_new_work());

        if actions.refuse_new_guest_work {
            prop_assert!(actions.bound_history);
        }
        if actions.bound_history {
            prop_assert!(actions.coalesce_replaceable_presence);
        }

        let encoded = serde_json::to_string(&level);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let expected_json = format!("\"{}\"", level.as_str());
            prop_assert_eq!(&json, &expected_json);
            let decoded: Result<OverloadLevel, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, level);
            }
        }
    }

    #[test]
    fn controller_escalation_and_backlog_promotion(
        band in hotness_band_strategy(),
        samples in 0_usize..32_usize,
        queued_bytes in prop_oneof![Just(0_u64), 1_u64..1024_u64],
        queued_frames in prop_oneof![Just(0_u64), 1_u64..64_u64],
        oldest_age_ms in prop_oneof![Just(0_u64), 1_u64..5000_u64],
    ) {
        let mut controller = OverloadController::default();
        let hotness = make_hotness(band, samples);
        let host = make_host(queued_bytes, queued_frames, oldest_age_ms);
        let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;

        let report = controller.observe(&hotness, &host);

        let expected_level = match (band, has_backlog) {
            (HotnessBand::Healthy, _) => OverloadLevel::Healthy,
            (HotnessBand::Warning, _) => OverloadLevel::Warning,
            (HotnessBand::Critical, false) => OverloadLevel::Critical,
            (HotnessBand::Critical, true) => OverloadLevel::RefusingNewWork,
        };

        prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(report.level, expected_level);
        prop_assert_eq!(report.actions, expected_level.actions());
        prop_assert_eq!(report.hotness_samples, samples);
        prop_assert_eq!(report.is_degraded(), expected_level.is_degraded());
        prop_assert_eq!(report.has_host_backlog(), has_backlog);
        prop_assert_eq!(
            report.signals.contains(&OverloadSignal::HostOutboundBacklog),
            has_backlog
        );

        prop_assert_eq!(controller.level(), expected_level);
        prop_assert_eq!(controller.actions(), expected_level.actions());
        prop_assert_eq!(controller.is_degraded(), expected_level.is_degraded());
        prop_assert_eq!(
            controller.is_refusing_new_work(),
            expected_level.is_refusing_new_work()
        );
        prop_assert_eq!(controller.report_ref(), &report);
        prop_assert_eq!(controller.report(), report);
    }

    #[test]
    fn controller_recovery_hysteresis_requires_full_healthy_window_and_zero_backlog(
        degraded_band in prop_oneof![Just(HotnessBand::Warning), Just(HotnessBand::Critical)],
        initial_backlog in any::<bool>(),
        short_samples in 0_usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_samples in OVERLOAD_RECOVERY_WINDOW_SAMPLES..24_usize,
        linger_bytes in 1_u64..1024_u64,
    ) {
        let mut controller = OverloadController::default();
        let initial_host = if initial_backlog {
            make_host(64, 1, 10)
        } else {
            HostCapacitySnapshot::default()
        };
        let entered = controller.observe(&make_hotness(degraded_band, 4), &initial_host);
        prop_assert!(entered.is_degraded());

        // Short healthy window with cleared backlog must NOT recover yet.
        let held_short = controller.observe(
            &make_hotness(HotnessBand::Healthy, short_samples),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(held_short.level, entered.level);

        // Full healthy window while backlog still exists must NOT recover yet.
        let held_backlog = controller.observe(
            &make_hotness(HotnessBand::Healthy, full_samples),
            &make_host(linger_bytes, 0, 0),
        );
        prop_assert_eq!(held_backlog.level, entered.level);

        // Full healthy window AND cleared backlog recovers to Healthy.
        let recovered = controller.observe(
            &make_hotness(HotnessBand::Healthy, full_samples),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(recovered.level, OverloadLevel::Healthy);
        prop_assert!(!recovered.is_degraded());
        prop_assert!(!recovered.has_host_backlog());
        prop_assert_eq!(recovered.signal_count(), 0);
    }

    #[test]
    fn overload_report_default_and_serde_roundtrip(
        band in hotness_band_strategy(),
        samples in 0_usize..24_usize,
        has_backlog in any::<bool>(),
    ) {
        let default_report = OverloadReport::default();
        prop_assert_eq!(default_report.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(default_report.level, OverloadLevel::Healthy);
        prop_assert!(!default_report.is_degraded());
        prop_assert!(!default_report.has_host_backlog());
        prop_assert_eq!(default_report.signal_count(), 0);

        let mut controller = OverloadController::default();
        let host = if has_backlog {
            make_host(32, 2, 5)
        } else {
            HostCapacitySnapshot::default()
        };
        let report = controller.observe(&make_hotness(band, samples), &host);

        let encoded = serde_json::to_string(&report);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<OverloadReport, _> = serde_json::from_str(&json);
            prop_assert!(decoded.is_ok());
            if let Ok(roundtripped) = decoded {
                prop_assert_eq!(roundtripped, report);
            }
        }
    }
}
