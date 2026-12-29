//! Deep property-based invariants for `id_worlds::world::overload`:
//! degradation ladder monotonicity, `OverloadController` escalation &
//! recovery-window hysteresis over arbitrary observation traces, and
//! `#[serde(deny_unknown_fields)]` / `policy_version` default deserialization.
//!
//! Audited module: `pkgs/id/crates/id-worlds/src/world/overload.rs`.
//! Refs #20785.

#![allow(missing_docs)]

use id_worlds::world::{
    HostCapacitySnapshot, HotnessBand, HotnessReport, OVERLOAD_POLICY_VERSION,
    OverloadActions, OverloadController, OverloadLevel,
    OverloadReport,
};
use id_worlds::world::overload::OVERLOAD_RECOVERY_WINDOW_SAMPLES;
use proptest::prelude::*;

fn level_strategy() -> impl Strategy<Value = OverloadLevel> {
    prop_oneof![
        Just(OverloadLevel::Healthy),
        Just(OverloadLevel::Warning),
        Just(OverloadLevel::Critical),
        Just(OverloadLevel::RefusingNewWork),
    ]
}

fn band_strategy() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn overload_level_actions_are_cumulative_and_match_serde_label(
        a in level_strategy(),
        b in level_strategy(),
    ) {
        let act_a = a.actions();
        let act_b = b.actions();
        if a <= b {
            prop_assert!(!act_a.coalesce_replaceable_presence || act_b.coalesce_replaceable_presence);
            prop_assert!(!act_a.bound_history || act_b.bound_history);
            prop_assert!(!act_a.refuse_new_guest_work || act_b.refuse_new_guest_work);
        }
        prop_assert_eq!(a.is_degraded(), !a.is_healthy());
        prop_assert_eq!(a.is_degraded(), act_a.any_active());
        prop_assert_eq!(a.is_refusing_new_work(), act_a.refuse_new_guest_work);

        let serialized = serde_json::to_string(&a);
        prop_assert!(serialized.is_ok());
        if let Ok(s) = serialized {
            prop_assert_eq!(s, format!("\"{}\"", a.as_str()));
        }
    }

    #[test]
    fn overload_controller_enforces_immediate_escalation_and_windowed_recovery(
        steps in proptest::collection::vec(
            (band_strategy(), 0_usize..=16, 0_u64..=4, 0_u64..=4, 0_u64..=4),
            1..=20,
        ),
    ) {
        let mut controller = OverloadController::default();
        let mut expected_level = OverloadLevel::Healthy;

        for (band, samples, queued_bytes, queued_frames, oldest_age_ms) in steps {
            let hotness = HotnessReport {
                band,
                fired: Vec::new(),
                samples,
            };
            let mut host = HostCapacitySnapshot::default();
            host.outbound.queued_bytes = queued_bytes;
            host.outbound.queued_frames = queued_frames;
            host.oldest_session_queued_age_ms = oldest_age_ms;

            let has_backlog = queued_bytes > 0 || queued_frames > 0 || oldest_age_ms > 0;
            let mut target = match band {
                HotnessBand::Healthy => OverloadLevel::Healthy,
                HotnessBand::Warning => OverloadLevel::Warning,
                HotnessBand::Critical => OverloadLevel::Critical,
            };
            if has_backlog && target == OverloadLevel::Critical {
                target = OverloadLevel::RefusingNewWork;
            }
            if target >= expected_level
                || (samples >= OVERLOAD_RECOVERY_WINDOW_SAMPLES && !has_backlog)
            {
                expected_level = target;
            }

            let report = controller.observe(&hotness, &host);
            prop_assert_eq!(report.level, expected_level);
            prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
            prop_assert_eq!(report.actions, expected_level.actions());
            prop_assert_eq!(report.hotness_samples, samples);
            prop_assert_eq!(report.is_degraded(), expected_level.is_degraded());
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
    }

    #[test]
    fn overload_report_roundtrips_fills_default_version_and_rejects_unknown_fields(
        level in level_strategy(),
        hotness_samples in 0_usize..=64,
    ) {
        let report = OverloadReport {
            policy_version: OVERLOAD_POLICY_VERSION,
            level,
            signals: Vec::new(),
            actions: level.actions(),
            hotness_samples,
        };
        let encoded = serde_json::to_string(&report);
        prop_assert!(encoded.is_ok());
        if let Ok(s) = encoded {
            let decoded: Result<OverloadReport, _> = serde_json::from_str(&s);
            prop_assert_eq!(decoded.ok(), Some(report.clone()));
        }

        // Omitting policy_version defaults to OVERLOAD_POLICY_VERSION.
        let mut val = serde_json::to_value(&report).unwrap_or_default();
        if let Some(obj) = val.as_object_mut() {
            obj.remove("policy_version");
        }
        let decoded_default: Result<OverloadReport, _> = serde_json::from_value(val.clone());
        prop_assert_eq!(decoded_default.ok(), Some(report));

        // Unknown fields on OverloadReport and OverloadActions must be rejected.
        if let Some(obj) = val.as_object_mut() {
            obj.insert("unknown_field".to_owned(), serde_json::json!(true));
        }
        prop_assert!(serde_json::from_value::<OverloadReport>(val).is_err());

        let mut act_val = serde_json::to_value(level.actions()).unwrap_or_default();
        if let Some(obj) = act_val.as_object_mut() {
            obj.insert("unknown_field".to_owned(), serde_json::json!(1));
        }
        prop_assert!(serde_json::from_value::<OverloadActions>(act_val).is_err());
    }
}
