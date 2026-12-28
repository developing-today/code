//! Property-based tests for `id_worlds::world::overload` (`#20785`).
//!
//! Verifies monotonic degradation-ladder actions, immediate escalation,
//! hysteresis hold on short windows or live outbound backlog, full-window
//! recovery when backlog clears, and strict JSON round-trip fidelity with
//! `deny_unknown_fields`.

use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
    OVERLOAD_POLICY_VERSION, OutboundSnapshot, OverloadActions, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use proptest::prelude::*;

fn arb_band() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn arb_level() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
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
    /// Every `OverloadLevel` satisfies monotonic ladder invariants:
    /// - `actions()` flags are cumulative along `Ord`
    /// - `is_healthy() == !is_degraded()`
    /// - `any_active() == is_degraded()`
    /// - `as_str()` matches the JSON serialized string form
    #[test]
    fn overload_level_ordering_actions_and_serde_invariants(
        a in arb_level(),
        b in arb_level(),
    ) {
        let act_a = a.actions();
        let act_b = b.actions();

        prop_assert_eq!(a.is_healthy(), !a.is_degraded());
        prop_assert_eq!(act_a.any_active(), a.is_degraded());
        prop_assert_eq!(act_a.refuse_new_guest_work, a.is_refusing_new_work());

        if a <= b {
            prop_assert!(!act_a.coalesce_replaceable_presence || act_b.coalesce_replaceable_presence);
            prop_assert!(!act_a.bound_history || act_b.bound_history);
            prop_assert!(!act_a.refuse_new_guest_work || act_b.refuse_new_guest_work);
        }

        let Ok(json) = serde_json::to_string(&a) else {
            return Err(TestCaseError::fail("serialize OverloadLevel failed"));
        };
        prop_assert_eq!(json.as_str(), format!("\"{}\"", a.as_str()));
        let Ok(roundtrip) = serde_json::from_str::<OverloadLevel>(&json) else {
            return Err(TestCaseError::fail("deserialize OverloadLevel failed"));
        };
        prop_assert_eq!(roundtrip, a);
    }

    /// Arbitrary observation traces preserve every controller invariant:
    /// - Escalation is immediate (`target >= current` always adopts `target`).
    /// - Stepping down NEVER occurs when `samples < OVERLOAD_RECOVERY_WINDOW_SAMPLES`
    ///   or when any host outbound backlog metric is non-zero.
    /// - `report()`, `report_ref()`, `level()`, `actions()`, `is_degraded()`,
    ///   and `is_refusing_new_work()` stay mutually consistent and round-trip JSON.
    #[test]
    fn controller_trace_enforces_hysteresis_backlog_and_serde_roundtrip(
        steps in prop::collection::vec(
            (arb_band(), 0_usize..16, 0_u64..4, 0_u64..4, 0_u64..4),
            1..24,
        )
    ) {
        let mut controller = OverloadController::default();
        prop_assert_eq!(controller.level(), OverloadLevel::Healthy);
        prop_assert!(!controller.is_degraded());

        for (band, samples, q_bytes, q_frames, oldest_age) in steps {
            let prev_level = controller.level();
            let hotness = make_hotness(band, samples);
            let host = make_host(q_bytes, q_frames, oldest_age);
            let has_backlog = q_bytes > 0 || q_frames > 0 || oldest_age > 0;

            let mut target = match band {
                HotnessBand::Healthy => OverloadLevel::Healthy,
                HotnessBand::Warning => OverloadLevel::Warning,
                HotnessBand::Critical => OverloadLevel::Critical,
            };
            if has_backlog && target == OverloadLevel::Critical {
                target = OverloadLevel::RefusingNewWork;
            }

            let report = controller.observe(&hotness, &host);

            if target >= prev_level {
                prop_assert_eq!(report.level, target);
                prop_assert_eq!(report.has_host_backlog(), has_backlog);
            } else if samples >= OVERLOAD_RECOVERY_WINDOW_SAMPLES && !has_backlog {
                prop_assert_eq!(report.level, target);
                prop_assert!(!report.has_host_backlog());
            } else {
                prop_assert_eq!(report.level, prev_level);
            }

            prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
            prop_assert_eq!(report.hotness_samples, samples);
            prop_assert_eq!(report.actions, report.level.actions());
            prop_assert_eq!(report.level, controller.level());
            prop_assert_eq!(report.actions, controller.actions());
            prop_assert_eq!(report.is_degraded(), controller.is_degraded());
            prop_assert_eq!(report.level.is_refusing_new_work(), controller.is_refusing_new_work());
            prop_assert_eq!(report.signal_count(), report.signals.len());
            prop_assert_eq!(controller.report_ref(), &report);
            prop_assert_eq!(controller.report(), report.clone());

            // JSON round-trip fidelity for OverloadReport and OverloadActions.
            let Ok(encoded) = serde_json::to_string(&report) else {
                return Err(TestCaseError::fail("serialize OverloadReport failed"));
            };
            let Ok(decoded) = serde_json::from_str::<OverloadReport>(&encoded) else {
                return Err(TestCaseError::fail("deserialize OverloadReport failed"));
            };
            prop_assert_eq!(decoded, report);

            let Ok(act_json) = serde_json::to_string(&controller.actions()) else {
                return Err(TestCaseError::fail("serialize OverloadActions failed"));
            };
            let Ok(act_back) = serde_json::from_str::<OverloadActions>(&act_json) else {
                return Err(TestCaseError::fail("deserialize OverloadActions failed"));
            };
            prop_assert_eq!(act_back, controller.actions());
        }
    }

    /// `OverloadReport` and `OverloadActions` reject unknown JSON fields
    /// (`#[serde(deny_unknown_fields)]`), while `OverloadSignal::HostOutboundBacklog`
    /// is never added when all host backlog counters are zero.
    #[test]
    fn backlog_signal_only_fires_when_nonzero_and_unknown_fields_are_rejected(
        band in arb_band(),
        samples in 0_usize..16,
        unknown_key in "[a-z]{3,12}",
    ) {
        prop_assume!(
            unknown_key != "policy_version"
                && unknown_key != "level"
                && unknown_key != "signals"
                && unknown_key != "actions"
                && unknown_key != "hotness_samples"
        );

        let mut controller = OverloadController::default();
        let report = controller.observe(&make_hotness(band, samples), &HostCapacitySnapshot::default());
        prop_assert!(!report.has_host_backlog());
        prop_assert!(!report.signals.contains(&OverloadSignal::HostOutboundBacklog));

        let bad_json = format!(
            "{{\"level\":\"healthy\",\"signals\":[],\"actions\":{{\"coalesce_replaceable_presence\":false,\"bound_history\":false,\"refuse_new_guest_work\":false}},\"hotness_samples\":0,\"{unknown_key}\":1}}"
        );
        prop_assert!(serde_json::from_str::<OverloadReport>(&bad_json).is_err());
    }
}
