//! Property-based and boundary audit tests for `id_worlds::world::overload`
//! (`pkgs/id/crates/id-worlds/src/world/overload.rs`).
//!
//! Refs #19837, Refs #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
    OVERLOAD_POLICY_VERSION, OutboundSnapshot, OverloadActions, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use proptest::prelude::*;

fn band_strategy() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn signal_strategy() -> impl Strategy<Value = HotnessSignal> {
    prop_oneof![
        Just(HotnessSignal::CommandRate),
        Just(HotnessSignal::QueueGrowth),
        Just(HotnessSignal::CommandLatency),
        Just(HotnessSignal::JournalLatency),
    ]
}

fn backlog_snapshot(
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
    fn escalation_is_immediate_and_sub_window_or_backlog_blocks_recovery(
        initial_mode in 0u8..=2u8,
        steps in prop::collection::vec(
            (band_strategy(), signal_strategy(), 0usize..=16usize, any::<bool>()),
            1..=20,
        ),
    ) {
        let mut controller = OverloadController::default();
        let (init_band, init_host) = match initial_mode {
            0 => (HotnessBand::Warning, HostCapacitySnapshot::default()),
            1 => (HotnessBand::Critical, HostCapacitySnapshot::default()),
            _ => (HotnessBand::Critical, backlog_snapshot(1, 0, 0)),
        };
        // Even with samples == 0, initial escalation takes effect immediately.
        let init_report = controller.observe(
            &HotnessReport {
                band: init_band,
                fired: vec![FiredSignal {
                    signal: HotnessSignal::CommandLatency,
                    band: init_band,
                }],
                samples: 0,
            },
            &init_host,
        );
        prop_assert!(init_report.is_degraded());

        for (band, signal, raw_samples, has_backlog) in steps {
            // Force at least one recovery blocker: either samples < 8 or live backlog.
            let samples = if has_backlog {
                raw_samples
            } else {
                raw_samples % OVERLOAD_RECOVERY_WINDOW_SAMPLES
            };
            let prev_level = controller.level();
            let prev_signals = controller.report_ref().signals.clone();

            let host = if has_backlog {
                backlog_snapshot(0, 1, 0)
            } else {
                HostCapacitySnapshot::default()
            };
            let hotness = HotnessReport {
                band,
                fired: if band == HotnessBand::Healthy {
                    Vec::new()
                } else {
                    vec![FiredSignal { signal, band }]
                },
                samples,
            };

            let target = match (band, has_backlog) {
                (HotnessBand::Healthy, _) => OverloadLevel::Healthy,
                (HotnessBand::Warning, _) => OverloadLevel::Warning,
                (HotnessBand::Critical, false) => OverloadLevel::Critical,
                (HotnessBand::Critical, true) => OverloadLevel::RefusingNewWork,
            };

            let report = controller.observe(&hotness, &host);

            // Recovery is blocked, so level can never decrease.
            prop_assert!(report.level >= prev_level);
            prop_assert_eq!(report.hotness_samples, samples);
            if target >= prev_level {
                prop_assert_eq!(report.level, target);
            } else {
                prop_assert_eq!(report.level, prev_level);
                prop_assert_eq!(&report.signals, &prev_signals);
            }
        }
    }

    #[test]
    fn multi_signal_preservation_and_host_backlog_trigger_equivalence(
        band in band_strategy(),
        fired_pairs in prop::collection::vec((signal_strategy(), band_strategy()), 0..=8),
        samples in 0usize..=16usize,
        queued_bytes in prop_oneof![Just(0u64), 1u64..=10_000],
        queued_frames in prop_oneof![Just(0u64), 1u64..=10_000],
        oldest_age_ms in prop_oneof![Just(0u64), 1u64..=10_000],
    ) {
        let mut controller = OverloadController::default();
        let fired: Vec<FiredSignal> = fired_pairs
            .iter()
            .map(|&(signal, b)| FiredSignal { signal, band: b })
            .collect();
        let hotness = HotnessReport {
            band,
            fired: fired.clone(),
            samples,
        };
        let host = backlog_snapshot(queued_bytes, queued_frames, oldest_age_ms);
        let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;

        let report = controller.observe(&hotness, &host);

        let expected_count = fired.len() + usize::from(has_backlog);
        prop_assert_eq!(report.signal_count(), expected_count);
        prop_assert_eq!(report.has_host_backlog(), has_backlog);

        for (idx, f) in fired.iter().enumerate() {
            prop_assert_eq!(
                &report.signals[idx],
                &OverloadSignal::WorldHotness {
                    signal: f.signal,
                    band: f.band,
                }
            );
        }
        if has_backlog {
            prop_assert_eq!(
                report.signals.last(),
                Some(&OverloadSignal::HostOutboundBacklog)
            );
        }

        // Canonical `as_str()` always matches the serialized JSON enum string.
        let level_json = serde_json::to_value(report.level).unwrap();
        prop_assert_eq!(level_json.as_str(), Some(report.level.as_str()));
    }

    #[test]
    fn full_window_cleared_backlog_steps_down_to_any_lower_target(
        lower_band in band_strategy(),
        samples in OVERLOAD_RECOVERY_WINDOW_SAMPLES..=64usize,
    ) {
        let mut controller = OverloadController::default();
        controller.observe(
            &HotnessReport {
                band: HotnessBand::Critical,
                fired: vec![FiredSignal {
                    signal: HotnessSignal::QueueGrowth,
                    band: HotnessBand::Critical,
                }],
                samples: 1,
            },
            &backlog_snapshot(0, 0, 5),
        );
        prop_assert!(controller.is_refusing_new_work());

        let mut cloned = controller.clone();
        let next_hotness = HotnessReport {
            band: lower_band,
            fired: if lower_band == HotnessBand::Healthy {
                Vec::new()
            } else {
                vec![FiredSignal {
                    signal: HotnessSignal::JournalLatency,
                    band: lower_band,
                }]
            },
            samples,
        };
        let empty = HostCapacitySnapshot::default();

        let r1 = controller.observe(&next_hotness, &empty);
        let r2 = cloned.observe(&next_hotness, &empty);
        prop_assert_eq!(&r1, &r2);

        let expected_level = match lower_band {
            HotnessBand::Healthy => OverloadLevel::Healthy,
            HotnessBand::Warning => OverloadLevel::Warning,
            HotnessBand::Critical => OverloadLevel::Critical,
        };
        prop_assert_eq!(r1.level, expected_level);
        prop_assert_eq!(r1.actions, expected_level.actions());
        prop_assert_eq!(r1.is_degraded(), expected_level != OverloadLevel::Healthy);
        prop_assert!(!controller.is_refusing_new_work());
        prop_assert!(!r1.has_host_backlog());
    }
}

#[test]
fn serde_default_policy_version_and_signal_tag_round_trip() {
    // Omitting `policy_version` in JSON defaults to `OVERLOAD_POLICY_VERSION`.
    let raw = serde_json::json!({
        "level": "warning",
        "signals": [
            { "kind": "world_hotness", "signal": "command_rate", "band": "warning" },
            { "kind": "host_outbound_backlog" }
        ],
        "actions": {
            "coalesce_replaceable_presence": true,
            "bound_history": false,
            "refuse_new_guest_work": false
        },
        "hotness_samples": 4
    });
    let parsed: OverloadReport = serde_json::from_value(raw).unwrap();
    assert_eq!(parsed.policy_version, OVERLOAD_POLICY_VERSION);
    assert_eq!(parsed.level, OverloadLevel::Warning);
    assert_eq!(parsed.signal_count(), 2);
    assert!(parsed.has_host_backlog());
    assert!(parsed.actions.any_active());

    for level in [
        OverloadLevel::Healthy,
        OverloadLevel::Warning,
        OverloadLevel::Critical,
        OverloadLevel::RefusingNewWork,
    ] {
        let json = serde_json::to_value(level).unwrap();
        assert_eq!(json.as_str(), Some(level.as_str()));
        let back: OverloadLevel = serde_json::from_value(json).unwrap();
        assert_eq!(back, level);
        assert_eq!(level.is_healthy(), level == OverloadLevel::Healthy);
        assert_eq!(level.is_degraded(), level != OverloadLevel::Healthy);
        assert_eq!(
            level.is_refusing_new_work(),
            level == OverloadLevel::RefusingNewWork
        );
        assert_eq!(level.actions().any_active(), level.is_degraded());
    }

    assert!(!OverloadActions::default().any_active());
}

#[test]
fn extreme_sample_counts_and_u64_max_backlog_fields_do_not_overflow() {
    let mut controller = OverloadController::default();
    let max_host = backlog_snapshot(u64::MAX, u64::MAX, u64::MAX);
    let refusing = controller.observe(
        &HotnessReport {
            band: HotnessBand::Critical,
            fired: vec![FiredSignal {
                signal: HotnessSignal::CommandLatency,
                band: HotnessBand::Critical,
            }],
            samples: usize::MAX,
        },
        &max_host,
    );
    assert_eq!(refusing.level, OverloadLevel::RefusingNewWork);
    assert_eq!(refusing.hotness_samples, usize::MAX);
    assert!(refusing.has_host_backlog());

    // Cleared backlog with exact recovery window threshold steps all the way back to Healthy.
    let recovered = controller.observe(
        &HotnessReport {
            band: HotnessBand::Healthy,
            fired: Vec::new(),
            samples: OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        },
        &HostCapacitySnapshot::default(),
    );
    assert_eq!(recovered.level, OverloadLevel::Healthy);
    assert!(!recovered.is_degraded());
    assert_eq!(recovered.signal_count(), 0);
}
