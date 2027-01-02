//! Property-based invariants for `id_worlds::world::overload`.
//!
//! Covers policy constants, `OverloadLevel` ordering and monotonic `OverloadActions`
//! ladder, serde round-trips for `OverloadReport` with `deny_unknown_fields`,
//! immediate escalation, full recovery-window hysteresis, and critical+backlog
//! escalation to `RefusingNewWork`.

use id_worlds::world::overload::{
    OVERLOAD_POLICY_VERSION, OVERLOAD_RECOVERY_WINDOW_SAMPLES, OverloadController, OverloadLevel,
    OverloadReport, OverloadSignal,
};
use id_worlds::world::{
    FiredSignal, HostCapacitySnapshot, HotnessBand, HotnessReport, HotnessSignal,
};
use proptest::prelude::*;

fn arb_band() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn arb_signal() -> impl Strategy<Value = HotnessSignal> {
    prop_oneof![
        Just(HotnessSignal::CommandRate),
        Just(HotnessSignal::QueueGrowth),
        Just(HotnessSignal::CommandLatency),
        Just(HotnessSignal::JournalLatency),
    ]
}

fn make_hotness(band: HotnessBand, samples: usize, sig: HotnessSignal) -> HotnessReport {
    let fired = if band == HotnessBand::Healthy {
        Vec::new()
    } else {
        vec![FiredSignal { signal: sig, band }]
    };
    HotnessReport {
        band,
        fired,
        samples,
    }
}

fn make_host(queued_bytes: u64, queued_frames: u64, age_ms: u64) -> HostCapacitySnapshot {
    let mut host = HostCapacitySnapshot::default();
    host.outbound.queued_bytes = queued_bytes;
    host.outbound.queued_frames = queued_frames;
    host.oldest_session_queued_age_ms = age_ms;
    host
}

#[test]
fn overload_constants_and_ladder_monotonicity() {
    assert_eq!(OVERLOAD_POLICY_VERSION, 1);
    assert_eq!(OVERLOAD_RECOVERY_WINDOW_SAMPLES, 8);

    let levels = [
        OverloadLevel::Healthy,
        OverloadLevel::Warning,
        OverloadLevel::Critical,
        OverloadLevel::RefusingNewWork,
    ];
    for pair in levels.windows(2) {
        assert!(pair[0] < pair[1]);
        let a = pair[0].actions();
        let b = pair[1].actions();
        assert!(!a.coalesce_replaceable_presence || b.coalesce_replaceable_presence);
        assert!(!a.bound_history || b.bound_history);
        assert!(!a.refuse_new_guest_work || b.refuse_new_guest_work);
    }

    assert!(OverloadLevel::Healthy.is_healthy());
    assert!(!OverloadLevel::Healthy.actions().any_active());
    assert!(OverloadLevel::RefusingNewWork.is_refusing_new_work());
    assert_eq!(OverloadLevel::Healthy.as_str(), "healthy");
    assert_eq!(OverloadLevel::Warning.as_str(), "warning");
    assert_eq!(OverloadLevel::Critical.as_str(), "critical");
    assert_eq!(OverloadLevel::RefusingNewWork.as_str(), "refusing_new_work");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `OverloadController` always keeps `report_ref()`, `level()`, `actions()`,
    /// `is_degraded()`, and `is_refusing_new_work()` consistent with the returned
    /// `OverloadReport`, and every report round-trips losslessly through JSON.
    #[test]
    fn controller_state_consistency_and_json_roundtrip(
        steps in prop::collection::vec(
            (arb_band(), 0_usize..16_usize, arb_signal(), 0_u64..4_u64, 0_u64..4_u64, 0_u64..4_u64),
            1..20,
        ),
    ) {
        let mut ctrl = OverloadController::default();
        for (band, samples, sig, q_bytes, q_frames, age_ms) in steps {
            let hot = make_hotness(band, samples, sig);
            let host = make_host(q_bytes, q_frames, age_ms);
            let report = ctrl.observe(&hot, &host);

            prop_assert_eq!(report.policy_version, OVERLOAD_POLICY_VERSION);
            prop_assert_eq!(report.level, ctrl.level());
            prop_assert_eq!(report.actions, ctrl.actions());
            prop_assert_eq!(report.is_degraded(), ctrl.is_degraded());
            prop_assert_eq!(report.level.is_refusing_new_work(), ctrl.is_refusing_new_work());
            prop_assert_eq!(report.actions.any_active(), report.is_degraded());
            prop_assert_eq!(report.hotness_samples, samples);
            prop_assert_eq!(report.signal_count(), report.signals.len());
            prop_assert_eq!(ctrl.report_ref(), &report);
            prop_assert_eq!(ctrl.report(), report.clone());

            let json_res = serde_json::to_string(&report);
            prop_assert!(json_res.is_ok());
            if let Ok(encoded) = json_res {
                let decoded: Result<OverloadReport, _> = serde_json::from_str(&encoded);
                prop_assert!(decoded.is_ok());
                if let Ok(rt) = decoded {
                    prop_assert_eq!(rt, report);
                }
            }
        }
    }

    /// Critical hotness combined with any positive host backlog escalates immediately
    /// to `RefusingNewWork` and includes `OverloadSignal::HostOutboundBacklog`.
    #[test]
    fn critical_plus_backlog_escalates_to_refusing_new_work(
        samples in 0_usize..16_usize,
        sig in arb_signal(),
        backlog_kind in 0_u8..3_u8,
        amount in 1_u64..10_000_u64,
    ) {
        let mut ctrl = OverloadController::default();
        let host = match backlog_kind {
            0 => make_host(amount, 0, 0),
            1 => make_host(0, amount, 0),
            _ => make_host(0, 0, amount),
        };
        let report = ctrl.observe(&make_hotness(HotnessBand::Critical, samples, sig), &host);
        prop_assert_eq!(report.level, OverloadLevel::RefusingNewWork);
        prop_assert!(report.is_degraded());
        prop_assert!(report.has_host_backlog());
        prop_assert!(report.signals.contains(&OverloadSignal::HostOutboundBacklog));
        prop_assert!(report.actions.refuse_new_guest_work);
    }

    /// Recovery from a degraded rung is blocked whenever `samples < OVERLOAD_RECOVERY_WINDOW_SAMPLES`
    /// OR any host backlog remains, and succeeds immediately once a full healthy window
    /// with zero backlog is observed.
    #[test]
    fn recovery_hysteresis_requires_full_window_and_zero_backlog(
        sig in arb_signal(),
        short_samples in 0_usize..OVERLOAD_RECOVERY_WINDOW_SAMPLES,
        full_extra in 0_usize..16_usize,
        backlog_amount in 1_u64..1024_u64,
    ) {
        let mut ctrl = OverloadController::default();
        let _ = ctrl.observe(
            &make_hotness(HotnessBand::Critical, 1, sig),
            &make_host(backlog_amount, 0, 0),
        );
        prop_assert_eq!(ctrl.level(), OverloadLevel::RefusingNewWork);

        // Partial healthy window without backlog cannot step down.
        let r_short = ctrl.observe(
            &make_hotness(HotnessBand::Healthy, short_samples, sig),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(r_short.level, OverloadLevel::RefusingNewWork);

        // Full healthy window WITH backlog still cannot step down.
        let full_samples = OVERLOAD_RECOVERY_WINDOW_SAMPLES.saturating_add(full_extra);
        let r_backlog = ctrl.observe(
            &make_hotness(HotnessBand::Healthy, full_samples, sig),
            &make_host(0, backlog_amount, 0),
        );
        prop_assert_eq!(r_backlog.level, OverloadLevel::RefusingNewWork);

        // Full healthy window with zero backlog recovers to Healthy.
        let r_ok = ctrl.observe(
            &make_hotness(HotnessBand::Healthy, full_samples, sig),
            &HostCapacitySnapshot::default(),
        );
        prop_assert_eq!(r_ok.level, OverloadLevel::Healthy);
        prop_assert!(!r_ok.is_degraded());
        prop_assert!(!r_ok.has_host_backlog());
    }

    /// `OverloadReport` rejects unknown JSON fields (`deny_unknown_fields`).
    #[test]
    fn report_rejects_unknown_fields(
        extra_key in "[a-z]{6,12}",
    ) {
        let payload = format!(
            "{{\"policy_version\":1,\"level\":\"healthy\",\"signals\":[],\"actions\":{{\"coalesce_replaceable_presence\":false,\"bound_history\":false,\"refuse_new_guest_work\":false}},\"hotness_samples\":0,\"{extra_key}\":true}}"
        );
        let decoded: Result<OverloadReport, _> = serde_json::from_str(&payload);
        prop_assert!(decoded.is_err());
    }
}
