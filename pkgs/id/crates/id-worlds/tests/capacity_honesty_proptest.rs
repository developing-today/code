//! Property-based tests for `id_worlds::capacity_honesty` (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

fn arb_thresholds() -> impl Strategy<Value = HonestyThresholds> {
    (
        100u32..=900,
        100u32..=1000,
        60u64..=86_400 * 14,
        60u64..=86_400 * 60,
        3_600u64..=86_400 * 90,
        60u64..=86_400,
    )
        .prop_map(
            |(watch_p, warn_p, warn_h, watch_h, window_secs, stale_after_secs)| {
                let (watch_permille, warn_permille) = if watch_p <= warn_p {
                    (watch_p, warn_p)
                } else {
                    (warn_p, watch_p)
                };
                let (warn_horizon_secs, watch_horizon_secs) = if warn_h <= watch_h {
                    (warn_h, watch_h)
                } else {
                    (watch_h, warn_h)
                };
                HonestyThresholds {
                    watch_permille,
                    warn_permille,
                    warn_horizon_secs,
                    watch_horizon_secs,
                    window_secs,
                    stale_after_secs,
                }
            },
        )
}

proptest! {
    /// Forecasting is invariant under arbitrary sample permutations and exact
    /// `(at_unix, value)` duplicates.
    #[test]
    fn forecast_is_permutation_and_duplicate_invariant(
        dim in arb_dimension(),
        cap in 1u64..=1_000_000,
        now in 1_000_000u64..=2_000_000_000,
        offsets in prop::collection::vec((0u64..=100_000, 0u64..=1_200_000), 1..25),
        thresholds in arb_thresholds(),
    ) {
        let mut samples: Vec<CapacitySample> = offsets
            .iter()
            .map(|&(dt, value)| CapacitySample {
                at_unix: now.saturating_sub(dt),
                value,
            })
            .collect();
        let baseline = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: samples.clone(),
            },
            now,
            &thresholds,
        );

        // Reverse order and duplicate every element.
        samples.reverse();
        let dup = samples.clone();
        samples.extend(dup);

        let permuted = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples,
            },
            now,
            &thresholds,
        );

        prop_assert_eq!(baseline, permuted);
    }

    /// Zero cap, out-of-window samples, and stale samples always report
    /// `ForecastStatus::Unavailable` with the exact reason rather than zero usage.
    #[test]
    fn unavailable_reasons_are_honest(
        dim in arb_dimension(),
        now in 1_000_000u64..=2_000_000_000,
        cap in 1u64..=100_000,
        val in 0u64..=100_000,
        thresholds in arb_thresholds(),
    ) {
        // 1. Zero cap -> NoCap
        let no_cap = forecast(
            &CapacityCurve {
                dimension: dim,
                cap: 0,
                samples: vec![CapacitySample { at_unix: now, value: val }],
            },
            now,
            &thresholds,
        );
        prop_assert!(!no_cap.is_available());
        prop_assert_eq!(no_cap.level(), None);
        prop_assert_eq!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // 2. Future sample (clock skew) only -> NoSamples
        let future_only = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![CapacitySample {
                    at_unix: now.saturating_add(1),
                    value: val,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            future_only.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // 3. In-window but older than stale_after_secs -> Stale
        if thresholds.window_secs > thresholds.stale_after_secs {
            let stale_at = now.saturating_sub(thresholds.stale_after_secs.saturating_add(1));
            let stale = forecast(
                &CapacityCurve {
                    dimension: dim,
                    cap,
                    samples: vec![CapacitySample {
                        at_unix: stale_at,
                        value: val,
                    }],
                },
                now,
                &thresholds,
            );
            prop_assert_eq!(
                stale.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::Stale,
                    measured_at_unix: Some(stale_at),
                }
            );
        }
    }

    /// Measured forecasts preserve distance-to-cap arithmetic, permille scaling,
    /// attention/reason consistency, and same-second burst maximum selection.
    #[test]
    fn measured_invariants_and_same_second_burst_max(
        dim in arb_dimension(),
        cap in 1u64..=10_000_000,
        now in 1_000_000u64..=2_000_000_000,
        low_burst in 0u64..=12_000_000,
        high_burst in 0u64..=12_000_000,
        thresholds in arb_thresholds(),
    ) {
        let expected_current = low_burst.max(high_burst);
        let curve = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now,
                    value: low_burst,
                },
                CapacitySample {
                    at_unix: now,
                    value: high_burst,
                },
            ],
        };
        let fc = forecast(&curve, now, &thresholds);
        prop_assert!(fc.is_available());
        let m = fc.measured().unwrap();
        prop_assert_eq!(m.current, expected_current);
        prop_assert_eq!(m.remaining, cap.saturating_sub(expected_current));
        let expected_permille =
            u32::try_from(u128::from(expected_current) * 1000 / u128::from(cap))
                .unwrap_or(u32::MAX);
        prop_assert_eq!(m.used_permille, expected_permille);
        prop_assert_eq!(m.measured_at_unix, now);
        // Single timestamp -> no trend.
        prop_assert_eq!(m.trend, None);

        if expected_current >= cap {
            prop_assert_eq!(m.level, CapacityLevel::AtCap);
            prop_assert_eq!(m.eta_secs, Some(0));
            prop_assert_eq!(&m.reasons, &[LevelReason::AtCap]);
        } else {
            prop_assert_eq!(m.eta_secs, None);
            prop_assert_eq!(m.level.requires_attention(), !m.reasons.is_empty());
        }
    }

    /// Pure linear rising, flat, and falling curves yield exact trend directions
    /// and consistent ETA presence/absence below cap.
    #[test]
    fn linear_curve_trend_and_eta_direction(
        dim in arb_dimension(),
        now in 10_000_000u64..=2_000_000_000,
        step_secs in 10u64..=600,
        rate_per_step in 1u64..=500,
        base_val in 0u64..=10_000,
    ) {
        let thresholds = HonestyThresholds::default();
        let cap = base_val.saturating_add(rate_per_step.saturating_mul(100)).saturating_add(1_000);

        // Rising curve (4 points)
        let rising_samples: Vec<CapacitySample> = (0u64..4)
            .map(|i| CapacitySample {
                at_unix: now - (3 - i) * step_secs,
                value: base_val + i * rate_per_step,
            })
            .collect();
        let rising = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: rising_samples,
            },
            now,
            &thresholds,
        );
        let rm = rising.measured().unwrap();
        prop_assert!(matches!(rm.trend, Some(Trend::Rising { .. })), "assertion failed");
        prop_assert!(rm.eta_secs.is_some());

        // Flat curve (4 points)
        let flat_samples: Vec<CapacitySample> = (0u64..4)
            .map(|i| CapacitySample {
                at_unix: now - (3 - i) * step_secs,
                value: base_val,
            })
            .collect();
        let flat = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: flat_samples,
            },
            now,
            &thresholds,
        );
        let fm = flat.measured().unwrap();
        prop_assert_eq!(fm.trend, Some(Trend::Flat));
        prop_assert_eq!(fm.eta_secs, None);

        // Falling curve (4 points)
        let top = base_val + 3 * rate_per_step;
        let falling_samples: Vec<CapacitySample> = (0u64..4)
            .map(|i| CapacitySample {
                at_unix: now - (3 - i) * step_secs,
                value: top - i * rate_per_step,
            })
            .collect();
        let falling = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: falling_samples,
            },
            now,
            &thresholds,
        );
        let lm = falling.measured().unwrap();
        prop_assert!(matches!(lm.trend, Some(Trend::Falling { .. })), "assertion failed");
        prop_assert_eq!(lm.eta_secs, None);
    }

    /// `capacity_report` sorts dimensions in canonical order and keeps
    /// `most_urgent`, `highest_level`, `unavailable`, and `has_unavailable` in sync.
    #[test]
    fn report_ordering_and_urgency_consistency(
        now in 1_000_000u64..=2_000_000_000,
        v_members in 0u64..=120,
        v_storage in 0u64..=120,
        fanout_has_cap in any::<bool>(),
        v_fanout in 0u64..=120,
    ) {
        let thresholds = HonestyThresholds::default();
        // Deliberately pass curves in reverse dimension order.
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: if fanout_has_cap { 100 } else { 0 },
                samples: vec![CapacitySample { at_unix: now, value: v_fanout }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: v_storage }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: v_members }],
            },
        ];

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.dimensions.len(), 3);
        prop_assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
        prop_assert_eq!(report.dimensions[1].dimension, CapacityDimension::StorageBytes);
        prop_assert_eq!(report.dimensions[2].dimension, CapacityDimension::FanOut);

        let unavail_count = report.unavailable().count();
        prop_assert_eq!(report.has_unavailable(), unavail_count > 0);
        prop_assert_eq!(report.has_unavailable(), !fanout_has_cap);
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(id_worlds::capacity_honesty::DimensionForecast::level)
        );
        let max_level = report
            .dimensions
            .iter()
            .filter_map(id_worlds::capacity_honesty::DimensionForecast::level)
            .max();
        prop_assert_eq!(report.highest_level(), max_level);
    }
}
