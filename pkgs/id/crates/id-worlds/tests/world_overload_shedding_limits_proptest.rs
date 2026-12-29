//! Property-based tests for `id_worlds::world::overload` shedding ladder,
//! recovery hysteresis, and serialization invariants (Refs #20785).

use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
    OVERLOAD_POLICY_VERSION, OverloadActions, OverloadController, OverloadLevel, OverloadReport,
    OverloadSignal,
};
use proptest::prelude::*;

fn arb_hotness_band() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn arb_hotness_signal() -> impl Strategy<Value = HotnessSignal> {
    prop_oneof![
        Just(HotnessSignal::CommandRate),
        Just(HotnessSignal::QueueGrowth),
        Just(HotnessSignal::CommandLatency),
        Just(HotnessSignal::JournalLatency),
    ]
}

fn arb_overload_level() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
    ]
}

fn arb_fired_signal() -> impl Strategy<Value = FiredSignal> {
    (arb_hotness_signal(), arb_hotness_band())
        .prop_map(|(signal, band)| FiredSignal { signal, band })
}

fn arb_hotness_report() -> impl Strategy<Value = HotnessReport> {
    (
        arb_hotness_band(),
        proptest::collection::vec(arb_fired_signal(), 0..=4),
        0usize..=16,
    )
        .prop_map(|(band, fired, samples)| HotnessReport {
            band,
            fired,
            samples,
        })
}

fn arb_host_snapshot() -> impl Strategy<Value = HostCapacitySnapshot> {
    (0u64..=1024, 0u64..=64, 0u64..=5000).prop_map(
        |(queued_bytes, queued_frames, oldest_session_queued_age_ms)| {
            let mut host = HostCapacitySnapshot::default();
            host.outbound.queued_bytes = queued_bytes;
            host.outbound.queued_frames = queued_frames;
            host.oldest_session_queued_age_ms = oldest_session_queued_age_ms;
            host
        },
    )
}

fn has_live_backlog(host: &HostCapacitySnapshot) -> bool {
    host.outbound.queued_bytes > 0
        || host.outbound.queued_frames > 0
        || host.oldest_session_queued_age_ms > 0
}

proptest! {
    #[test]
    fn overload_level_actions_monotonic_and_labels_exact(level in arb_overload_level()) {
        let actions = level.actions();
        let expected = match level {
            OverloadLevel::Healthy => OverloadActions {
                coalesce_replaceable_presence: false,
                bound_history: false,
                refuse_new_guest_work: false,
            },
            OverloadLevel::Warning => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: false,
                refuse_new_guest_work: false,
            },
            OverloadLevel::Critical => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: true,
                refuse_new_guest_work: false,
            },
            OverloadLevel::RefusingNewWork => OverloadActions {
                coalesce_replaceable_presence: true,
                bound_history: true,
                refuse_new_guest_work: true,
            },
        };
        prop_assert_eq!(actions, expected);
        prop_assert_eq!(actions.any_active(), level.is_degraded());
        prop_assert_eq!(level.is_healthy(), !level.is_degraded());
        prop_assert_eq!(
            level.is_refusing_new_work(),
            level == OverloadLevel::RefusingNewWork
        );

        let serialized = serde_json::to_string(&level);
        prop_assert!(serialized.is_ok());
        if let Ok(json) = serialized {
            prop_assert_eq!(&json, &format!("\"{}\"", level.as_str()));
            let decoded: Result<OverloadLevel, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(level));
        }
    }

    #[test]
    fn overload_controller_immediate_escalation_and_backlog_promotion(
        hotness in arb_hotness_report(),
        host in arb_host_snapshot(),
    ) {
        let mut ctrl = OverloadController::default();
        let report = ctrl.observe(&hotness, &host);
        let backlog = has_live_backlog(&host);

        let expected_level = match (hotness.band, backlog) {
            (HotnessBand::Healthy, _) => OverloadLevel::Healthy,
            (HotnessBand::Warning, _) => OverloadLevel::Warning,
            (HotnessBand::Critical, false) => OverloadLevel::Critical,
            (HotnessBand::Critical, true) => OverloadLevel::RefusingNewWork,
        };

        prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
        prop_assert_eq!(report.level, expected_level);
        prop_assert_eq!(report.actions, expected_level.actions());
        prop_assert_eq!(report.hotness_samples, hotness.samples);
        prop_assert_eq!(report.has_host_backlog(), backlog);
        prop_assert_eq!(
            report.signal_count(),
            hotness.fired.len().saturating_add(usize::from(backlog))
        );
        prop_assert_eq!(ctrl.level(), expected_level);
        prop_assert_eq!(ctrl.actions(), expected_level.actions());
        prop_assert_eq!(ctrl.is_degraded(), expected_level.is_degraded());
        prop_assert_eq!(
            ctrl.is_refusing_new_work(),
            expected_level.is_refusing_new_work()
        );
        prop_assert_eq!(ctrl.report_ref(), &report);
        prop_assert_eq!(ctrl.report(), report);
    }

    #[test]
    fn overload_controller_recovery_hysteresis_requires_full_window_and_clear_backlog(
        start_critical in any::<bool>(),
        start_backlog in any::<bool>(),
        short_samples in 0usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_samples in OVERLOAD_RECOVERY_WINDOW_SAMPLES..=32usize,
        backlog_bytes in 1u64..=4096,
    ) {
        let mut ctrl = OverloadController::default();
        let entry_band = if start_critical {
            HotnessBand::Critical
        } else {
            HotnessBand::Warning
        };
        let entry_hotness = HotnessReport {
            band: entry_band,
            fired: vec![FiredSignal {
                signal: HotnessSignal::CommandRate,
                band: entry_band,
            }],
            samples: OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        };
        let mut entry_host = HostCapacitySnapshot::default();
        if start_backlog {
            entry_host.outbound.queued_bytes = backlog_bytes;
        }
        let entered = ctrl.observe(&entry_hotness, &entry_host);
        prop_assert!(entered.is_degraded());

        // Partial healthy window without backlog must NOT step down.
        let partial_healthy = HotnessReport {
            band: HotnessBand::Healthy,
            fired: Vec::new(),
            samples: short_samples,
        };
        let clear_host = HostCapacitySnapshot::default();
        let held_short = ctrl.observe(&partial_healthy, &clear_host);
        prop_assert_eq!(held_short.level, entered.level);
        prop_assert_eq!(&held_short.signals, &entered.signals);
        prop_assert_eq!(held_short.hotness_samples, short_samples);

        // Full healthy window WITH live outbound backlog must NOT step down.
        let full_healthy = HotnessReport {
            band: HotnessBand::Healthy,
            fired: Vec::new(),
            samples: full_samples,
        };
        let mut busy_host = HostCapacitySnapshot::default();
        busy_host.outbound.queued_frames = 1;
        let held_busy = ctrl.observe(&full_healthy, &busy_host);
        prop_assert_eq!(held_busy.level, entered.level);
        prop_assert_eq!(&held_busy.signals, &entered.signals);
        prop_assert_eq!(held_busy.hotness_samples, full_samples);

        // Full healthy window AND no backlog steps down cleanly to Healthy.
        let recovered = ctrl.observe(&full_healthy, &clear_host);
        prop_assert_eq!(recovered.level, OverloadLevel::Healthy);
        prop_assert!(!recovered.is_degraded());
        prop_assert!(!recovered.has_host_backlog());
        prop_assert_eq!(recovered.signal_count(), 0);
        prop_assert!(!recovered.actions.any_active());
    }

    #[test]
    fn overload_report_serde_json_roundtrip(
        hotness in arb_hotness_report(),
        host in arb_host_snapshot(),
    ) {
        let mut ctrl = OverloadController::default();
        let report = ctrl.observe(&hotness, &host);
        let encoded = serde_json::to_string(&report);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            let decoded: Result<OverloadReport, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(report.clone()));
            for signal in &report.signals {
                let sig_json = serde_json::to_string(signal);
                prop_assert!(sig_json.is_ok());
                if let Ok(sj) = sig_json {
                    let sig_dec: Result<OverloadSignal, _> = serde_json::from_str(&sj);
                    prop_assert_eq!(sig_dec.ok(), Some(signal.clone()));
                }
            }
        }
    }
}
