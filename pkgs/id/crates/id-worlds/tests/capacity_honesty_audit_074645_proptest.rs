//! Additive property-based and boundary audit tests for
//! `id_worlds::capacity_honesty` (`Run 20261230-074645`, `Refs #20785`).
//!
//! Focuses on contracts not pinned by earlier suites:
//! - Positive value-scaling invariance: multiplying `cap` and every sample
//!   value by `k >= 1` preserves `used_permille`, `eta_secs`, `level`, and
//!   `reasons` while scaling `current` and `remaining` linearly.
//! - Sub-unit-per-day rising slope: `Trend::Rising { per_day: 0 }` still
//!   yields a finite exact rational `eta_secs`.
//! - Exact `cap - 1` vs `cap` transition for `cap > 1000` (`used_permille`
//!   floor truncation at `999` vs `1000`, `Warn` vs `AtCap`).
//! - Full `CapacityReport` accessor coherence (`dimension`, `has_unavailable`,
//!   `highest_level`, `most_urgent`, `is_available`, `measured`).
//! - Inverted-threshold warn-before-watch precedence and wire-name contracts.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;

const DAY_SECS: u64 = 86_400;

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

proptest! {
    #[test]
    fn prop_positive_value_scaling_preserves_permille_eta_level_and_reasons(
        dimension in arb_dimension(),
        cap in 100_u64..=1_000_000,
        scale in 1_u64..=1_000,
        now in 10_000_000_u64..=2_000_000_000,
        offsets_and_vals in prop::collection::vec((1_u64..=(29 * DAY_SECS), 0_u64..=1_200_000), 1..=9),
        latest_val in 0_u64..=1_200_000,
    ) {
        let mut base_samples: Vec<CapacitySample> = offsets_and_vals
            .into_iter()
            .map(|(ago, value)| CapacitySample {
                at_unix: now.saturating_sub(ago),
                value,
            })
            .collect();
        base_samples.push(CapacitySample {
            at_unix: now,
            value: latest_val,
        });

        let scaled_samples: Vec<CapacitySample> = base_samples
            .iter()
            .map(|s| CapacitySample {
                at_unix: s.at_unix,
                value: s.value.saturating_mul(scale),
            })
            .collect();

        let thresholds = HonestyThresholds::default();
        let base_curve = CapacityCurve {
            dimension,
            cap,
            samples: base_samples,
        };
        let scaled_curve = CapacityCurve {
            dimension,
            cap: cap.saturating_mul(scale),
            samples: scaled_samples,
        };

        let base_fc = forecast(&base_curve, now, &thresholds);
        let scaled_fc = forecast(&scaled_curve, now, &thresholds);
        let (Some(base_m), Some(scaled_m)) = (base_fc.measured(), scaled_fc.measured()) else {
            return Err(TestCaseError::fail("expected measured forecasts"));
        };

        prop_assert_eq!(scaled_m.current, base_m.current.saturating_mul(scale));
        prop_assert_eq!(scaled_m.remaining, base_m.remaining.saturating_mul(scale));
        prop_assert_eq!(scaled_m.used_permille, base_m.used_permille);
        prop_assert_eq!(scaled_m.eta_secs, base_m.eta_secs);
        prop_assert_eq!(scaled_m.level, base_m.level);
        prop_assert_eq!(&scaled_m.reasons, &base_m.reasons);
    }

    #[test]
    fn prop_sub_unit_per_day_rising_slope_reports_zero_per_day_with_exact_finite_eta(
        dimension in arb_dimension(),
        cap in 10_u64..=10_000,
        span_days in 2_u64..=14,
        now in 10_000_000_u64..=2_000_000_000,
        frac in 0_u64..=100,
    ) {
        let start_val = (cap.saturating_sub(2)).saturating_mul(frac) / 100;
        let current_val = start_val.saturating_add(1);
        let span_secs = span_days.saturating_mul(DAY_SECS);
        let curve = CapacityCurve {
            dimension,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now.saturating_sub(span_secs),
                    value: start_val,
                },
                CapacitySample {
                    at_unix: now,
                    value: current_val,
                },
            ],
        };
        let thresholds = HonestyThresholds::default();
        let fc = forecast(&curve, now, &thresholds);
        let Some(m) = fc.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };

        let expected_remaining = cap.saturating_sub(current_val);
        prop_assert_eq!(m.remaining, expected_remaining);
        prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: 0 }));
        prop_assert_eq!(m.eta_secs, Some(expected_remaining.saturating_mul(span_secs)));
    }

    #[test]
    fn prop_cap_minus_one_vs_at_cap_transition_and_permille_floor_truncation(
        dimension in arb_dimension(),
        cap in 1_001_u64..=10_000_000,
        now in 10_000_000_u64..=2_000_000_000,
    ) {
        let thresholds = HonestyThresholds::default();
        let below_curve = CapacityCurve {
            dimension,
            cap,
            samples: vec![CapacitySample {
                at_unix: now,
                value: cap.saturating_sub(1),
            }],
        };
        let at_curve = CapacityCurve {
            dimension,
            cap,
            samples: vec![CapacitySample {
                at_unix: now,
                value: cap,
            }],
        };

        let Some(below) = forecast(&below_curve, now, &thresholds).measured().cloned() else {
            return Err(TestCaseError::fail("expected measured forecast for cap - 1"));
        };
        let Some(at_cap) = forecast(&at_curve, now, &thresholds).measured().cloned() else {
            return Err(TestCaseError::fail("expected measured forecast for cap"));
        };

        prop_assert_eq!(below.remaining, 1);
        prop_assert_eq!(below.used_permille, 999);
        prop_assert_eq!(below.trend, None);
        prop_assert_eq!(below.eta_secs, None);
        prop_assert_eq!(below.level, CapacityLevel::Warn);
        prop_assert!(below.level.requires_attention());
        prop_assert_eq!(below.reasons, vec![LevelReason::UsedAboveWarn]);

        prop_assert_eq!(at_cap.remaining, 0);
        prop_assert_eq!(at_cap.used_permille, 1000);
        prop_assert_eq!(at_cap.eta_secs, Some(0));
        prop_assert_eq!(at_cap.level, CapacityLevel::AtCap);
        prop_assert!(at_cap.level.requires_attention());
        prop_assert_eq!(at_cap.reasons, vec![LevelReason::AtCap]);
    }

    #[test]
    fn prop_report_accessors_and_most_urgent_consistent_across_mixed_states(
        now in 10_000_000_u64..=2_000_000_000,
        modes in prop::array::uniform3(0_u8..=4),
        vals in prop::array::uniform3(0_u64..=1_100),
        reverse_input in any::<bool>(),
    ) {
        let dims = [
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ];
        let thresholds = HonestyThresholds::default();
        let mut curves = Vec::with_capacity(3);
        for idx in 0..3 {
            let (cap, samples) = match modes[idx] {
                0 => (0, vec![CapacitySample { at_unix: now, value: vals[idx] }]),
                1 => (1_000, Vec::new()),
                2 => (
                    1_000,
                    vec![CapacitySample {
                        at_unix: now.saturating_sub(thresholds.stale_after_secs.saturating_add(1)),
                        value: vals[idx],
                    }],
                ),
                _ => (1_000, vec![CapacitySample { at_unix: now, value: vals[idx] }]),
            };
            curves.push(CapacityCurve {
                dimension: dims[idx],
                cap,
                samples,
            });
        }
        if reverse_input {
            curves.reverse();
        }

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.dimensions.len(), 3);
        prop_assert_eq!(report.dimensions[0].dimension, CapacityDimension::Members);
        prop_assert_eq!(report.dimensions[1].dimension, CapacityDimension::StorageBytes);
        prop_assert_eq!(report.dimensions[2].dimension, CapacityDimension::FanOut);

        let unavailable_count = report.unavailable().count();
        prop_assert_eq!(report.has_unavailable(), unavailable_count > 0);
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(|entry| entry.level())
        );

        for dim in dims {
            let Some(entry) = report.dimension(dim) else {
                return Err(TestCaseError::fail("expected dimension in report"));
            };
            prop_assert_eq!(entry.is_available(), entry.measured().is_some());
            prop_assert_eq!(entry.level(), entry.measured().map(|m| m.level));
        }

        if let Some(urgent) = report.most_urgent() {
            let Some(urgent_level) = urgent.level() else {
                return Err(TestCaseError::fail("most_urgent must be measured"));
            };
            for entry in &report.dimensions {
                if let Some(lvl) = entry.level() {
                    prop_assert!(lvl <= urgent_level);
                    if lvl == urgent_level {
                        prop_assert!(urgent.dimension <= entry.dimension);
                    }
                }
            }
        } else {
            prop_assert_eq!(unavailable_count, 3);
        }
    }
}

#[test]
fn inverted_thresholds_prioritize_warn_over_watch_on_both_axes() {
    let now = 1_800_000_000_u64;
    let thresholds = HonestyThresholds {
        watch_permille: 800,
        warn_permille: 500,
        warn_horizon_secs: 20 * DAY_SECS,
        watch_horizon_secs: 5 * DAY_SECS,
        window_secs: 30 * DAY_SECS,
        stale_after_secs: 3_600,
    };
    // 60% used (above inverted warn_permille=500, below watch_permille=800)
    // Rising 40 units/day -> 400 remaining -> 10 days ETA (within inverted warn_horizon=20d).
    let curve = CapacityCurve {
        dimension: CapacityDimension::Members,
        cap: 1_000,
        samples: vec![
            CapacitySample {
                at_unix: now.saturating_sub(DAY_SECS),
                value: 560,
            },
            CapacitySample {
                at_unix: now,
                value: 600,
            },
        ],
    };
    let fc = forecast(&curve, now, &thresholds);
    assert!(fc.is_available());
    let Some(m) = fc.measured() else {
        return;
    };
    assert_eq!(m.used_permille, 600);
    assert_eq!(m.eta_secs, Some(10 * DAY_SECS));
    assert_eq!(m.level, CapacityLevel::Warn);
    assert_eq!(
        m.reasons,
        vec![
            LevelReason::UsedAboveWarn,
            LevelReason::EtaWithinWarnHorizon,
        ]
    );
}

#[test]
fn dimension_level_wire_names_and_unavailable_metadata_match_contract() {
    assert_eq!(CapacityDimension::Members.as_str(), "members");
    assert_eq!(CapacityDimension::StorageBytes.as_str(), "storage_bytes");
    assert_eq!(CapacityDimension::FanOut.as_str(), "fan_out");

    assert_eq!(CapacityLevel::Ok.as_str(), "ok");
    assert!(!CapacityLevel::Ok.requires_attention());
    assert_eq!(CapacityLevel::Watch.as_str(), "watch");
    assert!(CapacityLevel::Watch.requires_attention());
    assert_eq!(CapacityLevel::Warn.as_str(), "warn");
    assert!(CapacityLevel::Warn.requires_attention());
    assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");
    assert!(CapacityLevel::AtCap.requires_attention());

    let now = 1_800_000_000_u64;
    let thresholds = HonestyThresholds::default();
    let stale_at = now.saturating_sub(thresholds.stale_after_secs.saturating_add(10));

    let no_cap = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: now,
                value: 5,
            }],
        },
        now,
        &thresholds,
    );
    assert_eq!(
        no_cap.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::NoCap,
            measured_at_unix: None,
        }
    );

    let stale = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::FanOut,
            cap: 100,
            samples: vec![CapacitySample {
                at_unix: stale_at,
                value: 50,
            }],
        },
        now,
        &thresholds,
    );
    assert_eq!(
        stale.status,
        ForecastStatus::Unavailable {
            reason: UnavailableReason::Stale,
            measured_at_unix: Some(stale_at),
        }
    );
}
