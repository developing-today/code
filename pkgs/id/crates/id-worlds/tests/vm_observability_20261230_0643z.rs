//! Integration tests for `id_worlds::vm_observability` privacy, remote-phase
//! honesty, and frame budget evaluation invariants (Refs #31724).

use id_worlds::vm_observability::{
    BudgetClass, IsolationTag, MAX_METRIC_SLUG_LEN, MetricSlug, ObservabilityError, PhaseBreakdown,
    RemotePhaseBreakdown, RemotePhaseState, RuntimeSupportMode, TargetTier, VmFrameMetrics,
};

fn baseline_metrics() -> Result<VmFrameMetrics, ObservabilityError> {
    Ok(VmFrameMetrics {
        build_id: MetricSlug::new("cloud-vm-20261230")?,
        runtime_id: MetricSlug::new("wasmtime-49")?,
        system_id: MetricSlug::new("wasm4")?,
        profile_id: MetricSlug::new("default")?,
        tier: TargetTier::WasmtimeAot,
        isolation: IsolationTag::Isolated,
        support_mode: RuntimeSupportMode::Full,
        degraded_reason: None,
        budget_class: BudgetClass::Hz60,
        phases: PhaseBreakdown {
            cold_launch_ms: 2.0,
            validate_ms: 0.2,
            compile_ms: 1.5,
            guest_ms: 1.2,
            guest_p95_ms: 1.8,
            abi_ms: 0.1,
            render_ms: 0.4,
            snapshot_ms: 0.3,
            restore_ms: 0.1,
            input_to_visible_ms: 2.1,
        },
        remote_phases: RemotePhaseBreakdown::unknown(),
        frame_p95_ms: 5.0,
        peak_memory_bytes: 65_536,
        fuel_used: 160,
        fuel_limit: 10_000_000,
        audio_underruns: 0,
        ticks_executed: 120,
        ticks_skipped: 0,
        deadline_misses: 0,
        fuel_refused: false,
        cpu_wall_ratio: None,
        host_sensors: None,
    })
}

#[test]
fn metric_slug_enforces_exact_length_boundary_and_charset() -> Result<(), ObservabilityError> {
    assert_eq!(MetricSlug::new(""), Err(ObservabilityError::EmptySlug));

    let max_ok = "a".repeat(MAX_METRIC_SLUG_LEN);
    let slug = MetricSlug::new(&max_ok)?;
    assert_eq!(slug.as_str(), max_ok.as_str());

    let roundtrip = MetricSlug::try_from(String::from(slug))?;
    assert_eq!(roundtrip.as_str().len(), MAX_METRIC_SLUG_LEN);

    let too_long = "a".repeat(MAX_METRIC_SLUG_LEN + 1);
    assert_eq!(
        MetricSlug::new(&too_long),
        Err(ObservabilityError::SlugTooLong {
            len: MAX_METRIC_SLUG_LEN + 1,
        })
    );

    assert_eq!(
        MetricSlug::new("BadSlug"),
        Err(ObservabilityError::InvalidSlugChar { ch: 'B' })
    );
    assert_eq!(
        MetricSlug::new("bad slug"),
        Err(ObservabilityError::InvalidSlugChar { ch: ' ' })
    );
    assert_eq!(
        MetricSlug::new("bad/slug"),
        Err(ObservabilityError::InvalidSlugChar { ch: '/' })
    );
    Ok(())
}

#[test]
fn metric_slug_rejects_privacy_tokens_and_compound_slugs() -> Result<(), ObservabilityError> {
    for rejected in [
        "rom-dump",
        "api-key",
        "api.key",
        "user-id",
        "rombytes",
        "save.payload",
        "auth-header",
        "auth_header",
        "private-key",
    ] {
        assert!(
            matches!(
                MetricSlug::new(rejected),
                Err(ObservabilityError::ForbiddenSlugToken { .. })
            ),
            "expected privacy rejection for {rejected}"
        );
    }

    let ok_slug = MetricSlug::new("wasm4-v1.0_fast")?;
    assert_eq!(ok_slug.as_str(), "wasm4-v1.0_fast");
    Ok(())
}

#[test]
fn remote_phase_breakdown_enforces_wall_vs_cpu_and_unknown_honesty()
-> Result<(), ObservabilityError> {
    RemotePhaseBreakdown::unknown().validate()?;

    let mut claimed_cpu = RemotePhaseBreakdown::unknown();
    claimed_cpu.wall_equals_cpu_claimed = true;
    assert_eq!(
        claimed_cpu.validate(),
        Err(ObservabilityError::WallEqualsCpuClaimed)
    );

    let mut leaked_unknown = RemotePhaseBreakdown::unknown();
    leaked_unknown.worker_ms = Some(1.5);
    assert_eq!(
        leaked_unknown.validate(),
        Err(ObservabilityError::UnexpectedRemoteTiming { field: "worker_ms" })
    );

    let measured_ok = RemotePhaseBreakdown {
        state: RemotePhaseState::Measured,
        worker_ms: Some(1.2),
        do_ms: Some(0.8),
        d1_ms: Some(2.4),
        queue_ms: Some(0.0),
        network_ms: Some(14.5),
        wall_equals_cpu_claimed: false,
    };
    measured_ok.validate()?;

    let mut measured_nan = measured_ok;
    measured_nan.d1_ms = Some(f64::NAN);
    assert_eq!(
        measured_nan.validate(),
        Err(ObservabilityError::InvalidTiming { field: "d1_ms" })
    );

    let mut measured_neg = measured_ok;
    measured_neg.network_ms = Some(-0.1);
    assert_eq!(
        measured_neg.validate(),
        Err(ObservabilityError::InvalidTiming {
            field: "network_ms",
        })
    );
    Ok(())
}

#[test]
fn vm_frame_metrics_validates_degraded_reason_and_fuel_refusal_honesty()
-> Result<(), ObservabilityError> {
    let mut missing_reason = baseline_metrics()?;
    missing_reason.support_mode = RuntimeSupportMode::Degraded;
    missing_reason.degraded_reason = None;
    assert_eq!(
        missing_reason.validate(),
        Err(ObservabilityError::EmptyDegradedReason)
    );

    missing_reason.degraded_reason = Some(String::from("   "));
    assert_eq!(
        missing_reason.validate(),
        Err(ObservabilityError::EmptyDegradedReason)
    );

    missing_reason.degraded_reason = Some(String::from("reduced-audio-fallback"));
    missing_reason.validate()?;

    let mut dishonest_fuel = baseline_metrics()?;
    dishonest_fuel.fuel_limit = 100;
    dishonest_fuel.fuel_used = 101;
    dishonest_fuel.fuel_refused = false;
    assert_eq!(
        dishonest_fuel.validate(),
        Err(ObservabilityError::FuelOverLimitWithoutRefusal)
    );

    dishonest_fuel.fuel_refused = true;
    let verdict = dishonest_fuel.evaluate_budget(None)?;
    assert!(!verdict.passed);
    assert!(verdict.fuel_refused);
    Ok(())
}

#[test]
fn evaluate_budget_checks_frame_guest_tick_skips_audio_and_baseline_regression()
-> Result<(), ObservabilityError> {
    let metrics = baseline_metrics()?;
    let verdict = metrics.evaluate_budget(Some(4.0))?;
    assert!(verdict.passed);
    assert!(verdict.no_silent_tick_skip);
    assert_eq!(verdict.budget_class, BudgetClass::Hz60);
    assert!((verdict.target_frame_ms - BudgetClass::Hz60.target_frame_ms()).abs() < f64::EPSILON);
    assert!((verdict.max_guest_p95_ms - BudgetClass::Hz60.max_guest_p95_ms()).abs() < f64::EPSILON);
    let Some(pct) = verdict.regression_pct else {
        return Err(ObservabilityError::InvalidTiming {
            field: "regression_pct",
        });
    };
    assert!((pct - 25.0).abs() < 1e-9);

    let zero_base = metrics.evaluate_budget(Some(0.0))?;
    assert_eq!(zero_base.regression_pct, None);

    assert_eq!(
        metrics.evaluate_budget(Some(-1.0)),
        Err(ObservabilityError::InvalidTiming {
            field: "baseline_p95_ms",
        })
    );

    let mut skipped_ticks = baseline_metrics()?;
    skipped_ticks.ticks_skipped = 1;
    let skip_verdict = skipped_ticks.evaluate_budget(None)?;
    assert!(!skip_verdict.no_silent_tick_skip);
    assert!(!skip_verdict.passed);

    let mut audio_glitch = baseline_metrics()?;
    audio_glitch.audio_underruns = 2;
    assert!(!audio_glitch.evaluate_budget(None)?.passed);

    let mut slow_guest = baseline_metrics()?;
    slow_guest.phases.guest_p95_ms = BudgetClass::Hz60.max_guest_p95_ms() + 1.0;
    assert!(!slow_guest.evaluate_budget(None)?.passed);
    Ok(())
}
