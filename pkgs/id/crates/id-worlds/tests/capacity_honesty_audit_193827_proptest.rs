//! Property-based audit tests for `id_worlds::capacity_honesty`.
//!
//! Exercises unavailability precedence (`NoCap`, `NoSamples`, `Stale`),
//! permutation and duplicate invariance, same-second burst max selection,
//! future-sample exclusion, exact linear-ramp trend and ceiling ETA math,
//! `AtCap`/over-cap invariants, and `capacity_report` aggregation and wire
//! serialization.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    DimensionForecast, ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason,
    capacity_report, forecast,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_800_000_000;
const SECONDS_PER_DAY: u64 = 86_400;

fn dim_strategy() -> impl Strategy<Value = CapacityDimension> {
    prop::sample::select(vec![
        CapacityDimension::Members,
        CapacityDimension::StorageBytes,
        CapacityDimension::FanOut,
    ])
}

proptest! {
    #[test]
    fn unavailable_precedence_no_cap_no_samples_and_stale(
        dimension in dim_strategy(),
        cap in 1u64..=10_000_000u64,
        stale_excess in 1u64..=86_400u64,
        future_offset in 1u64..=86_400u64,
        val in 0u64..=10_000_000u64,
    ) {
        let thresholds = HonestyThresholds::default();

        // cap == 0 always yields NoCap even with fresh samples.
        let no_cap_curve = CapacityCurve {
            dimension,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: BASE_NOW,
                value: val,
            }],
        };
        let no_cap = forecast(&no_cap_curve, BASE_NOW, &thresholds);
        prop_assert!(!no_cap.is_available());
        prop_assert_eq!(no_cap.level(), None);
        prop_assert_eq!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Only out-of-window (too old or future) samples yield NoSamples.
        let before_window = BASE_NOW.saturating_sub(thresholds.window_secs).saturating_sub(1);
        let no_samples_curve = CapacityCurve {
            dimension,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: before_window,
                    value: val,
                },
                CapacitySample {
                    at_unix: BASE_NOW.saturating_add(future_offset),
                    value: val,
                },
            ],
        };
        let no_samples = forecast(&no_samples_curve, BASE_NOW, &thresholds);
        prop_assert_eq!(
            no_samples.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // Newest in-window sample older than stale_after_secs yields Stale with its timestamp.
        let stale_ts = BASE_NOW
            .saturating_sub(thresholds.stale_after_secs)
            .saturating_sub(stale_excess);
        let stale_curve = CapacityCurve {
            dimension,
            cap,
            samples: vec![CapacitySample {
                at_unix: stale_ts,
                value: val,
            }],
        };
        let stale = forecast(&stale_curve, BASE_NOW, &thresholds);
        prop_assert_eq!(
            stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(stale_ts),
            }
        );
    }

    #[test]
    fn forecast_is_permutation_and_duplicate_invariant(
        dimension in dim_strategy(),
        cap in 10u64..=100_000u64,
        offsets in prop::collection::vec((0u64..=3_000u64, 0u64..=150_000u64), 1..=16),
    ) {
        let thresholds = HonestyThresholds::default();
        let samples: Vec<CapacitySample> = offsets
            .iter()
            .map(|&(dt, value)| CapacitySample {
                at_unix: BASE_NOW.saturating_sub(dt),
                value,
            })
            .collect();

        let base = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: samples.clone(),
            },
            BASE_NOW,
            &thresholds,
        );

        let mut reversed = samples.clone();
        reversed.reverse();
        let rev_forecast = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: reversed,
            },
            BASE_NOW,
            &thresholds,
        );
        prop_assert_eq!(&base, &rev_forecast);

        let mut duplicated = samples.clone();
        duplicated.extend(samples);
        let dup_forecast = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: duplicated,
            },
            BASE_NOW,
            &thresholds,
        );
        prop_assert_eq!(&base, &dup_forecast);
    }

    #[test]
    fn same_second_burst_selects_max_and_future_samples_are_ignored(
        dimension in dim_strategy(),
        cap in 100u64..=100_000u64,
        burst_values in prop::collection::vec(0u64..=200_000u64, 2..=8),
        future_val in 0u64..=200_000u64,
        future_delta in 1u64..=10_000u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let mut samples: Vec<CapacitySample> = burst_values
            .iter()
            .map(|&value| CapacitySample {
                at_unix: BASE_NOW,
                value,
            })
            .collect();
        samples.push(CapacitySample {
            at_unix: BASE_NOW.saturating_add(future_delta),
            value: future_val,
        });

        let result = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples,
            },
            BASE_NOW,
            &thresholds,
        );
        let expected_max = burst_values.iter().copied().max().unwrap_or(0);
        let Some(measured) = result.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };
        prop_assert_eq!(measured.current, expected_max);
        prop_assert_eq!(measured.measured_at_unix, BASE_NOW);
        // All in-window samples share a single instant, so no trend can be fitted.
        prop_assert_eq!(measured.trend, None);
    }

    #[test]
    fn exact_linear_ramp_yields_expected_trend_and_ceiling_eta(
        dimension in dim_strategy(),
        rate_per_sec in 1u64..=50u64,
        step_secs in 10u64..=300u64,
        steps in 2u64..=8u64,
        headroom in 1u64..=50_000u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let span = step_secs * (steps - 1);
        let start_ts = BASE_NOW.saturating_sub(span);

        // Rising ramp: v(t) = 100 + rate_per_sec * dt
        let mut rising_samples = Vec::new();
        for k in 0..steps {
            let dt = step_secs * k;
            rising_samples.push(CapacitySample {
                at_unix: start_ts + dt,
                value: 100 + rate_per_sec * dt,
            });
        }
        let current = 100 + rate_per_sec * span;
        let cap = current + headroom;
        let rising = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: rising_samples,
            },
            BASE_NOW,
            &thresholds,
        );
        let Some(m_rise) = rising.measured() else {
            return Err(TestCaseError::fail("expected measured rising forecast"));
        };
        prop_assert_eq!(m_rise.current, current);
        prop_assert_eq!(m_rise.remaining, headroom);
        prop_assert_eq!(
            m_rise.trend,
            Some(Trend::Rising {
                per_day: rate_per_sec * SECONDS_PER_DAY,
            })
        );
        prop_assert_eq!(m_rise.eta_secs, Some(headroom.div_ceil(rate_per_sec)));

        // Falling ramp: v(t) = current - rate_per_sec * dt
        let mut falling_samples = Vec::new();
        for k in 0..steps {
            let dt = step_secs * k;
            falling_samples.push(CapacitySample {
                at_unix: start_ts + dt,
                value: current - rate_per_sec * dt,
            });
        }
        let falling = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: falling_samples,
            },
            BASE_NOW,
            &thresholds,
        );
        let Some(m_fall) = falling.measured() else {
            return Err(TestCaseError::fail("expected measured falling forecast"));
        };
        prop_assert_eq!(
            m_fall.trend,
            Some(Trend::Falling {
                per_day: rate_per_sec * SECONDS_PER_DAY,
            })
        );
        prop_assert_eq!(m_fall.eta_secs, None);

        // Flat ramp: constant value across distinct instants.
        let flat_samples: Vec<CapacitySample> = (0..steps)
            .map(|k| CapacitySample {
                at_unix: start_ts + step_secs * k,
                value: 100,
            })
            .collect();
        let flat = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: flat_samples,
            },
            BASE_NOW,
            &thresholds,
        );
        let Some(m_flat) = flat.measured() else {
            return Err(TestCaseError::fail("expected measured flat forecast"));
        };
        prop_assert_eq!(m_flat.trend, Some(Trend::Flat));
        prop_assert_eq!(m_flat.eta_secs, None);
    }

    #[test]
    fn at_cap_and_below_cap_level_reason_invariants(
        dimension in dim_strategy(),
        cap in 1u64..=100_000u64,
        current in 0u64..=200_000u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let result = forecast(
            &CapacityCurve {
                dimension,
                cap,
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW,
                    value: current,
                }],
            },
            BASE_NOW,
            &thresholds,
        );
        let Some(measured) = result.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };

        if current >= cap {
            prop_assert_eq!(measured.remaining, 0);
            prop_assert!(measured.used_permille >= 1000);
            prop_assert_eq!(measured.eta_secs, Some(0));
            prop_assert_eq!(measured.level, CapacityLevel::AtCap);
            prop_assert_eq!(&measured.reasons, &vec![LevelReason::AtCap]);
            prop_assert!(measured.level.requires_attention());
        } else {
            prop_assert_eq!(measured.remaining, cap - current);
            prop_assert_eq!(measured.reasons.is_empty(), measured.level == CapacityLevel::Ok);
            prop_assert_eq!(measured.level.requires_attention(), !measured.reasons.is_empty());
        }
    }

    #[test]
    fn capacity_report_sorts_dimensions_and_tracks_most_urgent_and_unavailable(
        m_val in 0u64..=1_200u64,
        s_val in 0u64..=1_200u64,
        f_cap_zero in any::<bool>(),
    ) {
        let thresholds = HonestyThresholds::default();
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: if f_cap_zero { 0 } else { 1_000 },
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW,
                    value: 100,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 1_000,
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW,
                    value: s_val,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 1_000,
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW,
                    value: m_val,
                }],
            },
        ];

        let report = capacity_report(&curves, BASE_NOW, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, BASE_NOW);
        let dims: Vec<CapacityDimension> = report.dimensions.iter().map(|d| d.dimension).collect();
        prop_assert_eq!(
            dims,
            vec![
                CapacityDimension::Members,
                CapacityDimension::StorageBytes,
                CapacityDimension::FanOut,
            ]
        );
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(DimensionForecast::level)
        );
        prop_assert_eq!(report.has_unavailable(), f_cap_zero);
        prop_assert_eq!(report.unavailable().count(), usize::from(f_cap_zero));
        for d in [
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ] {
            prop_assert_eq!(report.dimension(d).map(|e| e.dimension), Some(d));
        }
    }
}

#[test]
fn wire_names_and_json_serialization_shape() -> Result<(), serde_json::Error> {
    assert_eq!(CapacityDimension::Members.as_str(), "members");
    assert_eq!(CapacityDimension::StorageBytes.as_str(), "storage_bytes");
    assert_eq!(CapacityDimension::FanOut.as_str(), "fan_out");

    assert_eq!(CapacityLevel::Ok.as_str(), "ok");
    assert_eq!(CapacityLevel::Watch.as_str(), "watch");
    assert_eq!(CapacityLevel::Warn.as_str(), "warn");
    assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");

    let thresholds = HonestyThresholds::default();
    let report = capacity_report(
        &[CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 100,
            samples: vec![CapacitySample {
                at_unix: BASE_NOW,
                value: 95,
            }],
        }],
        BASE_NOW,
        &thresholds,
    );
    let val = serde_json::to_value(&report)?;
    assert_eq!(val["schema"], CAPACITY_REPORT_SCHEMA);
    assert_eq!(val["generated_at_unix"], BASE_NOW);
    assert_eq!(val["dimensions"][0]["dimension"], "members");
    assert_eq!(val["dimensions"][0]["status"], "measured");
    assert_eq!(val["dimensions"][0]["level"], "warn");
    Ok(())
}
