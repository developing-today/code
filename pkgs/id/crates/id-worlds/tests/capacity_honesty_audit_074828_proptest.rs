//! Additive property-based audit tests for `id_worlds::capacity_honesty`
//! (batch `20261228-074828`, `Refs #20785`).
//!
//! Covers:
//! 1. Sample-order permutation invariance, future/out-of-window sample
//!    filtering, exact `(at_unix, value)` deduplication, and max-burst
//!    selection at the newest timestamp.
//! 2. `NoCap`, `NoSamples`, and `Stale` unavailability transitions plus
//!    over-cap `AtCap` invariants (`remaining == 0`, `eta_secs == Some(0)`,
//!    `used_permille >= 1000`, and saturation to `u32::MAX` without panic).
//! 3. Linear rising/falling trend sign accuracy, `reasons` urgency ordering,
//!    and `capacity_report` dimension ordering & `most_urgent`/`highest_level`
//!    consistency.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn forecast_sample_order_invariance_future_filtering_and_max_burst_at_latest(
        now in 2_700_000u64..=4_000_000u64,
        cap in 10u64..=100_000u64,
        burst_a in 0u64..=120_000u64,
        burst_b in 0u64..=120_000u64,
        earlier_val in 0u64..=100_000u64,
        future_val in 0u64..=100_000u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let latest_ts = now.saturating_sub(100);
        let earlier_ts = now.saturating_sub(1_000);
        let expired_ts = now.saturating_sub(thresholds.window_secs).saturating_sub(10);
        let future_ts = now.saturating_add(60);

        let forward = vec![
            CapacitySample { at_unix: expired_ts, value: cap.saturating_mul(2) },
            CapacitySample { at_unix: earlier_ts, value: earlier_val },
            CapacitySample { at_unix: latest_ts, value: burst_a },
            CapacitySample { at_unix: latest_ts, value: burst_b },
            // Exact duplicate should deduplicate without changing samples_used.
            CapacitySample { at_unix: latest_ts, value: burst_a },
            CapacitySample { at_unix: future_ts, value: future_val },
        ];
        let mut reversed = forward.clone();
        reversed.reverse();

        let c_fwd = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples: forward,
        };
        let c_rev = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples: reversed,
        };

        let f_fwd = forecast(&c_fwd, now, &thresholds);
        let f_rev = forecast(&c_rev, now, &thresholds);
        prop_assert_eq!(&f_fwd, &f_rev);

        let Some(measured) = f_fwd.measured() else {
            return Err(TestCaseError::fail("expected Measured forecast"));
        };
        prop_assert_eq!(measured.measured_at_unix, latest_ts);
        prop_assert_eq!(measured.current, burst_a.max(burst_b));
        let expected_samples = if burst_a == burst_b { 2usize } else { 3usize };
        prop_assert_eq!(measured.samples_used, expected_samples);
    }

    #[test]
    fn forecast_staleness_no_cap_and_over_cap_saturation(
        now in 100_000u64..=1_000_000u64,
        stale_after in 60u64..=7_200u64,
        extra_age in 1u64..=3_600u64,
        cap in 1u64..=1_000u64,
        over_delta in 0u64..=10_000u64,
    ) {
        let thresholds = HonestyThresholds {
            stale_after_secs: stale_after,
            ..HonestyThresholds::default()
        };

        // Zero cap -> Unavailable::NoCap
        let no_cap = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 0,
                samples: vec![CapacitySample { at_unix: now, value: 10 }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Stale sample (within window, older than stale_after_secs) -> Unavailable::Stale
        let stale_ts = now.saturating_sub(stale_after.saturating_add(extra_age));
        let stale = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap,
                samples: vec![CapacitySample { at_unix: stale_ts, value: 1 }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(stale_ts),
            }
        );

        // At or over cap -> AtCap, remaining == 0, eta_secs == Some(0), used_permille >= 1000
        let current = cap.saturating_add(over_delta);
        let at_cap = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples: vec![CapacitySample { at_unix: now, value: current }],
            },
            now,
            &thresholds,
        );
        let Some(m) = at_cap.measured() else {
            return Err(TestCaseError::fail("expected Measured for at_cap"));
        };
        prop_assert_eq!(m.remaining, 0);
        prop_assert_eq!(m.eta_secs, Some(0));
        prop_assert_eq!(m.level, CapacityLevel::AtCap);
        prop_assert_eq!(&m.reasons, &vec![LevelReason::AtCap]);
        prop_assert!(m.used_permille >= 1_000);

        // Extreme over-cap saturates used_permille to u32::MAX without panicking.
        let extreme = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 1,
                samples: vec![CapacitySample { at_unix: now, value: u64::MAX }],
            },
            now,
            &thresholds,
        );
        let Some(em) = extreme.measured() else {
            return Err(TestCaseError::fail("expected Measured for extreme over-cap"));
        };
        prop_assert_eq!(em.used_permille, u32::MAX);
        prop_assert_eq!(em.remaining, 0);
    }

    #[test]
    fn forecast_monotonic_linear_curve_trend_eta_and_report_ordering(
        now in 200_000u64..=1_000_000u64,
        base in 100u64..=500u64,
        step in 1u64..=50u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let cap = base.saturating_add(step.saturating_mul(20)).saturating_add(1_000);

        let rising_curve = CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap,
            samples: vec![
                CapacitySample { at_unix: now.saturating_sub(2_000), value: base },
                CapacitySample { at_unix: now.saturating_sub(1_000), value: base.saturating_add(step) },
                CapacitySample { at_unix: now, value: base.saturating_add(step.saturating_mul(2)) },
            ],
        };
        let falling_curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples: vec![
                CapacitySample { at_unix: now.saturating_sub(2_000), value: base.saturating_add(step.saturating_mul(2)) },
                CapacitySample { at_unix: now.saturating_sub(1_000), value: base.saturating_add(step) },
                CapacitySample { at_unix: now, value: base },
            ],
        };
        let missing_curve = CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap,
            samples: Vec::new(),
        };

        let report = capacity_report(&[rising_curve, missing_curve, falling_curve], now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.dimensions.len(), 3);
        prop_assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
        prop_assert_eq!(report.dimensions[1].dimension, CapacityDimension::StorageBytes);
        prop_assert_eq!(report.dimensions[2].dimension, CapacityDimension::FanOut);
        prop_assert!(report.has_unavailable());
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(id_worlds::capacity_honesty::DimensionForecast::level)
        );

        let Some(fan_out) = report.dimension(CapacityDimension::FanOut).and_then(|d| d.measured()) else {
            return Err(TestCaseError::fail("expected measured FanOut"));
        };
        prop_assert!(matches!(fan_out.trend, Some(Trend::Rising { .. })), "assertion failed");
        prop_assert!(fan_out.eta_secs.is_some());

        let Some(members) = report.dimension(CapacityDimension::Members).and_then(|d| d.measured()) else {
            return Err(TestCaseError::fail("expected measured Members"));
        };
        prop_assert!(matches!(members.trend, Some(Trend::Falling { .. })), "assertion failed");
        prop_assert_eq!(members.eta_secs, None);
    }
}
