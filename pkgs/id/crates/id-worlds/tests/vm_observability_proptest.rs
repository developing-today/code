//! Property-based tests for `id_worlds::vm_observability` (Refs #20785).

use id_worlds::vm_observability::{
    BudgetClass, FORBIDDEN_COMPOUND_SLUGS, FORBIDDEN_SLUG_TOKENS, IsolationTag,
    MAX_METRIC_SLUG_LEN, MetricSlug, ObservabilityError, PhaseBreakdown, RemotePhaseBreakdown,
    RemotePhaseState, RuntimeSupportMode, TargetTier, VmFrameMetrics,
};
use proptest::prelude::*;

fn safe_segment_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9]{1,8}".prop_filter("avoid forbidden tokens", |seg| {
        !FORBIDDEN_SLUG_TOKENS.contains(&seg.as_str())
            && !FORBIDDEN_COMPOUND_SLUGS.contains(&seg.as_str())
    })
}

fn valid_slug_strategy() -> impl Strategy<Value = String> {
    (
        safe_segment_strategy(),
        prop::collection::vec(
            (
                prop_oneof![Just('-'), Just('_'), Just('.')],
                safe_segment_strategy(),
            ),
            0..=3,
        ),
    )
        .prop_map(|(head, tail)| {
            let mut out = head;
            for (sep, seg) in tail {
                out.push(sep);
                out.push_str(&seg);
            }
            out
        })
        .prop_filter("valid slug bounds and compound check", |raw| {
            if raw.is_empty() || raw.len() > MAX_METRIC_SLUG_LEN {
                return false;
            }
            let normalized: String = raw
                .chars()
                .filter(|ch| !matches!(ch, '-' | '_' | '.'))
                .collect();
            !FORBIDDEN_COMPOUND_SLUGS.contains(&normalized.as_str())
        })
}

fn budget_class_strategy() -> impl Strategy<Value = BudgetClass> {
    prop_oneof![
        Just(BudgetClass::Hz60),
        Just(BudgetClass::Hz30),
        Just(BudgetClass::Turn),
    ]
}

fn target_tier_strategy() -> impl Strategy<Value = TargetTier> {
    prop_oneof![
        Just(TargetTier::BrowserWasm),
        Just(TargetTier::WasmtimeAot),
        Just(TargetTier::WasmtimeInterp),
        Just(TargetTier::Wasmi),
        Just(TargetTier::Native),
        Just(TargetTier::Tui),
        Just(TargetTier::AndroidWebview),
    ]
}

fn isolation_tag_strategy() -> impl Strategy<Value = IsolationTag> {
    prop_oneof![
        Just(IsolationTag::Isolated),
        Just(IsolationTag::Emulated),
        Just(IsolationTag::Physical),
    ]
}

fn nonneg_ms_strategy() -> impl Strategy<Value = f64> {
    (0u32..=50_000u32).prop_map(|tenths| f64::from(tenths) / 100.0)
}

fn make_metrics(
    budget_class: BudgetClass,
    tier: TargetTier,
    isolation: IsolationTag,
    frame_p95_ms: f64,
    guest_p95_ms: f64,
) -> Result<VmFrameMetrics, ObservabilityError> {
    Ok(VmFrameMetrics {
        build_id: MetricSlug::new("build-01")?,
        runtime_id: MetricSlug::new("wasmtime-aot")?,
        system_id: MetricSlug::new("chip8")?,
        profile_id: MetricSlug::new("default")?,
        tier,
        isolation,
        support_mode: RuntimeSupportMode::Full,
        degraded_reason: None,
        budget_class,
        phases: PhaseBreakdown {
            cold_launch_ms: 1.0,
            validate_ms: 0.5,
            compile_ms: 0.5,
            guest_ms: guest_p95_ms * 0.5,
            guest_p95_ms,
            abi_ms: 0.25,
            render_ms: 0.5,
            snapshot_ms: 0.25,
            restore_ms: 0.25,
            input_to_visible_ms: frame_p95_ms,
        },
        remote_phases: RemotePhaseBreakdown::unknown(),
        frame_p95_ms,
        peak_memory_bytes: 65_536,
        fuel_used: 1_000,
        fuel_limit: 10_000,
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn metric_slug_accepts_valid_ascii_and_roundtrips_json(raw in valid_slug_strategy()) {
        let slug = MetricSlug::new(&raw)
            .map_err(|err| TestCaseError::fail(format!("expected valid slug {raw:?}: {err}")))?;
        prop_assert_eq!(slug.as_str(), raw.as_str());

        let json = serde_json::to_string(&slug)
            .map_err(|err| TestCaseError::fail(format!("serialize failed: {err}")))?;
        let decoded: MetricSlug = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize failed: {err}")))?;
        prop_assert_eq!(&decoded, &slug);

        let owned = String::from(slug);
        prop_assert_eq!(owned, raw);
    }

    #[test]
    fn metric_slug_rejects_oversized_and_disallowed_characters(
        extra_len in 1usize..=32usize,
        bad_ch in prop_oneof![Just('A'), Just('Z'), Just(' '), Just('/'), Just(':'), Just('@')],
        prefix in "[a-z0-9]{0,8}",
        suffix in "[a-z0-9]{0,8}",
    ) {
        prop_assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));

        let too_long = "a".repeat(MAX_METRIC_SLUG_LEN + extra_len);
        prop_assert_eq!(
            MetricSlug::new(&too_long),
            Err(ObservabilityError::SlugTooLong { len: too_long.len() })
        );

        let bad_slug = format!("{prefix}{bad_ch}{suffix}");
        prop_assert_eq!(
            MetricSlug::new(&bad_slug),
            Err(ObservabilityError::InvalidSlugChar { ch: bad_ch })
        );
    }

    #[test]
    fn metric_slug_rejects_forbidden_segment_and_compound_tokens(
        token_idx in 0usize..FORBIDDEN_SLUG_TOKENS.len(),
        compound_idx in 0usize..FORBIDDEN_COMPOUND_SLUGS.len(),
        sep in prop_oneof![Just('-'), Just('_'), Just('.')],
        prefix in safe_segment_strategy(),
        suffix in safe_segment_strategy(),
    ) {
        let token = FORBIDDEN_SLUG_TOKENS[token_idx];
        let with_segment = format!("{prefix}{sep}{token}{sep}{suffix}");
        if with_segment.len() <= MAX_METRIC_SLUG_LEN {
            prop_assert!(
                matches!(
                    MetricSlug::new(&with_segment),
                    Err(ObservabilityError::ForbiddenSlugToken { .. })
                ),
                "expected forbidden token rejection for {with_segment:?}"
            );
        }

        let compound = FORBIDDEN_COMPOUND_SLUGS[compound_idx];
        let split_at = compound.len() / 2;
        let split_compound = format!("{}{sep}{}", &compound[..split_at], &compound[split_at..]);
        prop_assert!(
            matches!(
                MetricSlug::new(&split_compound),
                Err(ObservabilityError::ForbiddenSlugToken { .. })
            ),
            "expected forbidden compound rejection for {split_compound:?}"
        );
    }

    #[test]
    fn remote_phase_breakdown_enforces_honesty_and_bounds(
        worker_ms in prop::option::of(nonneg_ms_strategy()),
        do_ms in prop::option::of(nonneg_ms_strategy()),
        d1_ms in prop::option::of(nonneg_ms_strategy()),
        queue_ms in prop::option::of(nonneg_ms_strategy()),
        network_ms in prop::option::of(nonneg_ms_strategy()),
        bad_timing in prop_oneof![(-1000.0f64..-0.001f64), Just(f64::NAN), Just(f64::INFINITY)],
    ) {
        prop_assert_eq!(RemotePhaseBreakdown::unknown().validate(), Ok(()));

        let measured = RemotePhaseBreakdown {
            state: RemotePhaseState::Measured,
            worker_ms,
            do_ms,
            d1_ms,
            queue_ms,
            network_ms,
            wall_equals_cpu_claimed: false,
        };
        prop_assert_eq!(measured.validate(), Ok(()));

        let mut dishonest = measured;
        dishonest.wall_equals_cpu_claimed = true;
        prop_assert_eq!(
            dishonest.validate(),
            Err(ObservabilityError::WallEqualsCpuClaimed)
        );

        let mut bad_unknown = RemotePhaseBreakdown::unknown();
        bad_unknown.worker_ms = Some(1.0);
        prop_assert_eq!(
            bad_unknown.validate(),
            Err(ObservabilityError::UnexpectedRemoteTiming { field: "worker_ms" })
        );

        let mut invalid_num = measured;
        invalid_num.network_ms = Some(bad_timing);
        prop_assert_eq!(
            invalid_num.validate(),
            Err(ObservabilityError::InvalidTiming { field: "network_ms" })
        );
    }

    #[test]
    fn vm_frame_metrics_enforces_degraded_reason_and_fuel_invariants(
        budget_class in budget_class_strategy(),
        tier in target_tier_strategy(),
        isolation in isolation_tag_strategy(),
        whitespace in "[ \t\n]{0,6}",
        fuel_limit in 0u64..=10_000u64,
        overage in 1u64..=5_000u64,
    ) {
        let mut metrics = make_metrics(budget_class, tier, isolation, 4.0, 2.0)
            .map_err(|err| TestCaseError::fail(format!("fixture failed: {err}")))?;
        prop_assert_eq!(metrics.validate(), Ok(()));

        metrics.support_mode = RuntimeSupportMode::Degraded;
        metrics.degraded_reason = None;
        prop_assert_eq!(
            metrics.validate(),
            Err(ObservabilityError::EmptyDegradedReason)
        );

        metrics.degraded_reason = Some(whitespace);
        prop_assert_eq!(
            metrics.validate(),
            Err(ObservabilityError::EmptyDegradedReason)
        );

        metrics.degraded_reason = Some("reduced-audio".to_owned());
        prop_assert_eq!(metrics.validate(), Ok(()));

        metrics.fuel_limit = fuel_limit;
        metrics.fuel_used = fuel_limit.saturating_add(overage);
        metrics.fuel_refused = false;
        prop_assert_eq!(
            metrics.validate(),
            Err(ObservabilityError::FuelOverLimitWithoutRefusal)
        );

        metrics.fuel_refused = true;
        prop_assert_eq!(metrics.validate(), Ok(()));
    }

    #[test]
    fn evaluate_budget_matches_exact_pass_predicate_and_regression_delta(
        budget_class in budget_class_strategy(),
        tier in target_tier_strategy(),
        isolation in isolation_tag_strategy(),
        frame_p95_ms in nonneg_ms_strategy(),
        guest_p95_ms in nonneg_ms_strategy(),
        ticks_skipped in 0u64..=3u64,
        audio_underruns in 0u64..=3u64,
        deadline_misses in 0u64..=5u64,
        fuel_refused in any::<bool>(),
        baseline_p95_ms in prop::option::of(nonneg_ms_strategy()),
    ) {
        let mut metrics = make_metrics(budget_class, tier, isolation, frame_p95_ms, guest_p95_ms)
            .map_err(|err| TestCaseError::fail(format!("fixture failed: {err}")))?;
        metrics.ticks_skipped = ticks_skipped;
        metrics.audio_underruns = audio_underruns;
        metrics.deadline_misses = deadline_misses;
        metrics.fuel_refused = fuel_refused;

        let verdict = metrics
            .evaluate_budget(baseline_p95_ms)
            .map_err(|err| TestCaseError::fail(format!("evaluate_budget failed: {err}")))?;

        let target = budget_class.target_frame_ms();
        let max_guest = budget_class.max_guest_p95_ms();
        let expected_no_skip = ticks_skipped == 0;
        let expected_passed = frame_p95_ms <= target
            && guest_p95_ms <= max_guest
            && expected_no_skip
            && !fuel_refused
            && audio_underruns == 0;

        prop_assert_eq!(verdict.budget_class, budget_class);
        prop_assert_eq!(verdict.target_frame_ms.to_bits(), target.to_bits());
        prop_assert_eq!(verdict.max_guest_p95_ms.to_bits(), max_guest.to_bits());
        prop_assert_eq!(verdict.no_silent_tick_skip, expected_no_skip);
        prop_assert_eq!(verdict.passed, expected_passed);
        prop_assert_eq!(verdict.deadline_misses, deadline_misses);
        prop_assert_eq!(verdict.fuel_refused, fuel_refused);

        match baseline_p95_ms {
            Some(base) if base > 0.0 => {
                let expected = ((frame_p95_ms - base) / base) * 100.0;
                let observed = verdict
                    .regression_pct
                    .ok_or_else(|| TestCaseError::fail("missing regression_pct for positive baseline"))?;
                prop_assert!((observed - expected).abs() <= 1e-9);
            }
            _ => {
                prop_assert!(verdict.regression_pct.is_none());
            }
        }

        prop_assert_eq!(
            metrics.evaluate_budget(Some(-1.0)),
            Err(ObservabilityError::InvalidTiming { field: "baseline_p95_ms" })
        );
        prop_assert_eq!(
            metrics.evaluate_budget(Some(f64::NAN)),
            Err(ObservabilityError::InvalidTiming { field: "baseline_p95_ms" })
        );
    }
}
