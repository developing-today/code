//! Property-based tests for `id_worlds::vm_observability` privacy-safe slugs,
//! phase validation, remote honesty guards, and frame budget verdicts.

use id_worlds::vm_observability::{
    BudgetClass, FORBIDDEN_COMPOUND_SLUGS, FORBIDDEN_SLUG_TOKENS, IsolationTag,
    MAX_METRIC_SLUG_LEN, MetricSlug, ObservabilityError, PhaseBreakdown, RemotePhaseBreakdown,
    RemotePhaseState, RuntimeSupportMode, TargetTier, VmFrameMetrics,
};
use proptest::prelude::*;

fn safe_slug_strategy() -> impl Strategy<Value = String> {
    prop_oneof![
        "[a-z0-9]{1,12}",
        ("[a-z0-9]{1,8}", "[a-z0-9]{1,8}").prop_map(|(a, b)| format!("{a}-{b}")),
        ("[a-z0-9]{1,6}", "[a-z0-9]{1,6}").prop_map(|(a, b)| format!("{a}_{b}")),
    ]
    .prop_filter("exclude forbidden tokens", |s| {
        !FORBIDDEN_SLUG_TOKENS
            .iter()
            .any(|tok| s.split(['-', '_', '/']).any(|seg| seg == *tok))
            && !FORBIDDEN_COMPOUND_SLUGS.iter().any(|comp| s.contains(comp))
    })
}

fn nonneg_ms() -> impl Strategy<Value = f64> {
    0.0f64..=500.0f64
}

fn budget_class_strategy() -> impl Strategy<Value = BudgetClass> {
    prop_oneof![
        Just(BudgetClass::Hz60),
        Just(BudgetClass::Hz30),
        Just(BudgetClass::Turn),
    ]
}

fn valid_phases(guest_p95_ms: f64) -> PhaseBreakdown {
    PhaseBreakdown {
        cold_launch_ms: 1.0,
        validate_ms: 0.2,
        compile_ms: 0.8,
        guest_ms: guest_p95_ms,
        guest_p95_ms,
        abi_ms: 0.1,
        render_ms: 0.4,
        snapshot_ms: 0.2,
        restore_ms: 0.1,
        input_to_visible_ms: 1.5,
    }
}

fn make_metrics(
    budget_class: BudgetClass,
    frame_p95_ms: f64,
    guest_p95_ms: f64,
) -> Result<VmFrameMetrics, ObservabilityError> {
    Ok(VmFrameMetrics {
        build_id: MetricSlug::new("build-v1")?,
        runtime_id: MetricSlug::new("wasmtime-49")?,
        system_id: MetricSlug::new("wasm4")?,
        profile_id: MetricSlug::new("default")?,
        tier: TargetTier::WasmtimeAot,
        isolation: IsolationTag::Isolated,
        support_mode: RuntimeSupportMode::Full,
        degraded_reason: None,
        budget_class,
        phases: valid_phases(guest_p95_ms),
        remote_phases: RemotePhaseBreakdown::unknown(),
        frame_p95_ms,
        peak_memory_bytes: 1024,
        fuel_used: 500,
        fuel_limit: 1000,
        audio_underruns: 0,
        ticks_executed: 60,
        ticks_skipped: 0,
        deadline_misses: 0,
        fuel_refused: false,
        cpu_wall_ratio: None,
        host_sensors: None,
    })
}

proptest! {
    #[test]
    fn prop_metric_slug_accepts_valid_and_serde_roundtrips(raw in safe_slug_strategy()) {
        let Ok(slug) = MetricSlug::new(&raw) else {
            return Err(TestCaseError::fail(format!("expected valid slug: {raw}")));
        };
        prop_assert_eq!(slug.as_str(), raw.as_str());

        let Ok(json) = serde_json::to_string(&slug) else {
            return Err(TestCaseError::fail("failed to serialize MetricSlug"));
        };
        let Ok(decoded): Result<MetricSlug, _> = serde_json::from_str(&json) else {
            return Err(TestCaseError::fail("failed to deserialize MetricSlug"));
        };
        prop_assert_eq!(decoded, slug);
    }

    #[test]
    fn prop_metric_slug_rejects_empty_oversize_invalid_chars_and_forbidden_tokens(
        extra_len in 1usize..=32usize,
        // '.' is a legal slug separator in the current contract, so it is
        // not among the rejected characters.
        bad_ch in prop_oneof![Just('A'), Just('Z'), Just(' '), Just('@'), Just(':')],
        tok_idx in 0usize..FORBIDDEN_SLUG_TOKENS.len(),
        comp_idx in 0usize..FORBIDDEN_COMPOUND_SLUGS.len(),
    ) {
        prop_assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));

        let oversize = "a".repeat(MAX_METRIC_SLUG_LEN + extra_len);
        prop_assert_eq!(
            MetricSlug::new(&oversize),
            Err(ObservabilityError::SlugTooLong { len: oversize.len() })
        );

        let with_bad_char = format!("ok{bad_ch}slug");
        prop_assert_eq!(
            MetricSlug::new(&with_bad_char),
            Err(ObservabilityError::InvalidSlugChar { ch: bad_ch })
        );

        let tok = FORBIDDEN_SLUG_TOKENS[tok_idx];
        let with_tok = format!("app-{tok}-v1");
        prop_assert!(matches!(
            MetricSlug::new(&with_tok),
            Err(ObservabilityError::ForbiddenSlugToken { .. })
        ), "assertion failed");

        let comp = FORBIDDEN_COMPOUND_SLUGS[comp_idx];
        prop_assert!(matches!(
            MetricSlug::new(comp),
            Err(ObservabilityError::ForbiddenSlugToken { .. })
        ), "assertion failed");
    }

    #[test]
    fn prop_phase_and_remote_phase_validation_invariants(
        ms in nonneg_ms(),
        neg_ms in -500.0f64..-0.0001f64,
        remote_ms in nonneg_ms(),
    ) {
        let phases = valid_phases(ms);
        prop_assert!(phases.validate().is_ok());

        let mut neg_guest = phases.clone();
        neg_guest.guest_p95_ms = neg_ms;
        prop_assert!(matches!(
            neg_guest.validate(),
            Err(ObservabilityError::InvalidTiming { field: "guest_p95_ms" })
        ), "assertion failed");

        let mut nan_render = phases;
        nan_render.render_ms = f64::NAN;
        prop_assert!(matches!(
            nan_render.validate(),
            Err(ObservabilityError::InvalidTiming { field: "render_ms" })
        ), "assertion failed");

        let unknown = RemotePhaseBreakdown::unknown();
        prop_assert!(unknown.validate().is_ok());

        let mut wall_claimed = unknown.clone();
        wall_claimed.wall_equals_cpu_claimed = true;
        prop_assert_eq!(
            wall_claimed.validate(),
            Err(ObservabilityError::WallEqualsCpuClaimed)
        );

        let mut unexpected_timing = unknown;
        unexpected_timing.worker_ms = Some(remote_ms);
        prop_assert_eq!(
            unexpected_timing.validate(),
            Err(ObservabilityError::UnexpectedRemoteTiming { field: "worker_ms" })
        );

        let measured = RemotePhaseBreakdown {
            state: RemotePhaseState::Measured,
            worker_ms: Some(remote_ms),
            do_ms: Some(ms),
            d1_ms: None,
            queue_ms: None,
            network_ms: Some(remote_ms),
            wall_equals_cpu_claimed: false,
        };
        prop_assert!(measured.validate().is_ok());
    }

    #[test]
    fn prop_vm_frame_metrics_validate_and_evaluate_budget_invariants(
        budget_class in budget_class_strategy(),
        frame_p95_ms in nonneg_ms(),
        guest_p95_ms in nonneg_ms(),
        ticks_skipped in 0u64..=5u64,
        audio_underruns in 0u64..=3u64,
        deadline_misses in 0u64..=10u64,
        fuel_refused in any::<bool>(),
        baseline in proptest::option::of(0.0f64..=500.0f64),
    ) {
        let Ok(mut metrics) = make_metrics(budget_class, frame_p95_ms, guest_p95_ms) else {
            return Err(TestCaseError::fail("failed to construct baseline VmFrameMetrics"));
        };
        metrics.ticks_skipped = ticks_skipped;
        metrics.audio_underruns = audio_underruns;
        metrics.deadline_misses = deadline_misses;
        metrics.fuel_refused = fuel_refused;

        let Ok(verdict) = metrics.evaluate_budget(baseline) else {
            return Err(TestCaseError::fail("valid metrics should evaluate budget"));
        };
        prop_assert_eq!(verdict.budget_class, budget_class);
        prop_assert_eq!(verdict.target_frame_ms, budget_class.target_frame_ms());
        prop_assert_eq!(verdict.max_guest_p95_ms, budget_class.max_guest_p95_ms());
        prop_assert_eq!(verdict.no_silent_tick_skip, ticks_skipped == 0);
        prop_assert_eq!(verdict.deadline_misses, deadline_misses);
        prop_assert_eq!(verdict.fuel_refused, fuel_refused);

        let expected_passed = frame_p95_ms <= budget_class.target_frame_ms()
            && guest_p95_ms <= budget_class.max_guest_p95_ms()
            && ticks_skipped == 0
            && !fuel_refused
            && audio_underruns == 0;
        prop_assert_eq!(verdict.passed, expected_passed);

        match baseline {
            Some(base) if base > 0.0 => {
                let expected_pct = ((frame_p95_ms - base) / base) * 100.0;
                prop_assert_eq!(verdict.regression_pct, Some(expected_pct));
            }
            _ => {
                prop_assert_eq!(verdict.regression_pct, None);
            }
        }

        // Degraded mode without a non-empty reason fails closed.
        let mut degraded_missing = metrics.clone();
        degraded_missing.support_mode = RuntimeSupportMode::Degraded;
        degraded_missing.degraded_reason = Some("   ".to_owned());
        prop_assert_eq!(
            degraded_missing.validate(),
            Err(ObservabilityError::EmptyDegradedReason)
        );

        // Fuel over limit without refusal fails closed.
        let mut fuel_unhonest = metrics;
        fuel_unhonest.fuel_used = 2000;
        fuel_unhonest.fuel_limit = 1000;
        fuel_unhonest.fuel_refused = false;
        prop_assert_eq!(
            fuel_unhonest.validate(),
            Err(ObservabilityError::FuelOverLimitWithoutRefusal)
        );
    }
}
