//! Additive property-based and boundary audit tests for
//! [`id_worlds::capacity_honesty`] (Run 20261229-043803, Refs #20785).

use std::collections::BTreeSet;

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

const DAY_SECS: u64 = 86_400;

fn reason_level(reason: LevelReason) -> CapacityLevel {
    match reason {
        LevelReason::AtCap => CapacityLevel::AtCap,
        LevelReason::UsedAboveWarn | LevelReason::EtaWithinWarnHorizon => CapacityLevel::Warn,
        LevelReason::UsedAboveWatch | LevelReason::EtaWithinWatchHorizon => CapacityLevel::Watch,
    }
}

proptest! {
    #[test]
    fn prop_sample_permutation_and_duplication_invariance(
        cap in 1u64..100_000,
        now in 100_000u64..1_000_000,
        raw_points in prop::collection::vec((0u64..50_000, 0u64..120_000), 1..12),
    ) {
        let thresholds = HonestyThresholds {
            window_secs: 60_000,
            stale_after_secs: 60_000,
            ..HonestyThresholds::default()
        };
        let samples: Vec<CapacitySample> = raw_points
            .iter()
            .map(|&(dt, value)| CapacitySample {
                at_unix: now.saturating_sub(dt),
                value,
            })
            .collect();

        let mut reversed = samples.clone();
        reversed.reverse();

        let mut duplicated = samples.clone();
        duplicated.extend_from_slice(&samples);

        let f_orig = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples,
            },
            now,
            &thresholds,
        );
        let f_rev = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples: reversed,
            },
            now,
            &thresholds,
        );
        let f_dup = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples: duplicated,
            },
            now,
            &thresholds,
        );

        prop_assert_eq!(&f_orig, &f_rev);
        prop_assert_eq!(&f_orig, &f_dup);
    }

    #[test]
    fn prop_time_translation_invariance(
        cap in 1u64..1_000_000,
        base_now in 500_000u64..2_000_000,
        shift in 0u64..1_000_000_000,
        raw_points in prop::collection::vec((0u64..3_600, 0u64..1_200_000), 1..10),
    ) {
        let thresholds = HonestyThresholds::default();
        let samples_a: Vec<CapacitySample> = raw_points
            .iter()
            .map(|&(dt, value)| CapacitySample {
                at_unix: base_now.saturating_sub(dt),
                value,
            })
            .collect();
        let samples_b: Vec<CapacitySample> = samples_a
            .iter()
            .map(|s| CapacitySample {
                at_unix: s.at_unix.saturating_add(shift),
                value: s.value,
            })
            .collect();

        let fa = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap,
                samples: samples_a,
            },
            base_now,
            &thresholds,
        );
        let fb = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap,
                samples: samples_b,
            },
            base_now.saturating_add(shift),
            &thresholds,
        );

        match (&fa.status, &fb.status) {
            (ForecastStatus::Measured(ma), ForecastStatus::Measured(mb)) => {
                prop_assert_eq!(ma.current, mb.current);
                prop_assert_eq!(ma.remaining, mb.remaining);
                prop_assert_eq!(ma.used_permille, mb.used_permille);
                prop_assert_eq!(ma.samples_used, mb.samples_used);
                prop_assert_eq!(ma.trend, mb.trend);
                prop_assert_eq!(ma.eta_secs, mb.eta_secs);
                prop_assert_eq!(ma.level, mb.level);
                prop_assert_eq!(&ma.reasons, &mb.reasons);
                prop_assert_eq!(mb.measured_at_unix, ma.measured_at_unix.saturating_add(shift));
            }
            _ => {
                return Err(TestCaseError::fail("expected both forecasts to be Measured"));
            }
        }
    }

    #[test]
    fn prop_exact_linear_rising_flat_and_falling_curves(
        rate in 1u64..100,
        step_secs in 1u64..1_000,
        n_steps in 1u64..8,
        v0 in 0u64..10_000,
        headroom in 1u64..100_000,
    ) {
        let now = 10_000_000u64;
        let span = step_secs.saturating_mul(n_steps);
        let t0 = now.saturating_sub(span);
        let thresholds = HonestyThresholds {
            window_secs: span.saturating_add(10),
            stale_after_secs: 60,
            ..HonestyThresholds::default()
        };

        // 1. Linear rising ramp: exact slope = rate units/sec.
        let rising_samples: Vec<CapacitySample> = (0..=n_steps)
            .map(|k| {
                let dt = k.saturating_mul(step_secs);
                CapacitySample {
                    at_unix: t0.saturating_add(dt),
                    value: v0.saturating_add(rate.saturating_mul(dt)),
                }
            })
            .collect();
        let last_val = v0.saturating_add(rate.saturating_mul(span));
        let cap = last_val.saturating_add(headroom);
        let rising = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap,
                samples: rising_samples,
            },
            now,
            &thresholds,
        );
        let Some(m_rising) = rising.measured() else {
            return Err(TestCaseError::fail("expected measured rising forecast"));
        };
        prop_assert_eq!(
            m_rising.trend,
            Some(Trend::Rising {
                per_day: rate.saturating_mul(DAY_SECS),
            })
        );
        prop_assert_eq!(m_rising.remaining, headroom);
        prop_assert_eq!(m_rising.eta_secs, Some(headroom.div_ceil(rate)));

        // 2. Flat curve: slope = 0, eta = None.
        let flat_samples: Vec<CapacitySample> = (0..=n_steps)
            .map(|k| CapacitySample {
                at_unix: t0.saturating_add(k.saturating_mul(step_secs)),
                value: v0,
            })
            .collect();
        let flat = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: v0.saturating_add(headroom),
                samples: flat_samples,
            },
            now,
            &thresholds,
        );
        let Some(m_flat) = flat.measured() else {
            return Err(TestCaseError::fail("expected measured flat forecast"));
        };
        prop_assert_eq!(m_flat.trend, Some(Trend::Flat));
        prop_assert_eq!(m_flat.eta_secs, None);

        // 3. Linear falling curve: exact negative slope, eta = None.
        let falling_samples: Vec<CapacitySample> = (0..=n_steps)
            .map(|k| {
                let dt = k.saturating_mul(step_secs);
                CapacitySample {
                    at_unix: t0.saturating_add(dt),
                    value: last_val.saturating_sub(rate.saturating_mul(dt)),
                }
            })
            .collect();
        let falling = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap,
                samples: falling_samples,
            },
            now,
            &thresholds,
        );
        let Some(m_falling) = falling.measured() else {
            return Err(TestCaseError::fail("expected measured falling forecast"));
        };
        prop_assert_eq!(
            m_falling.trend,
            Some(Trend::Falling {
                per_day: rate.saturating_mul(DAY_SECS),
            })
        );
        prop_assert_eq!(m_falling.eta_secs, None);
    }

    #[test]
    fn prop_window_stale_and_future_boundaries(
        now in 200_000u64..1_000_000,
        window_secs in 1_000u64..50_000,
        stale_after_secs in 10u64..900,
        future_skew in 1u64..10_000,
    ) {
        let thresholds = HonestyThresholds {
            window_secs,
            stale_after_secs,
            ..HonestyThresholds::default()
        };

        // Zero cap always yields NoCap.
        let no_cap = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 0,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: 10,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            &no_cap.status,
            &ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );
        prop_assert!(!no_cap.is_available());

        // Only future samples or samples strictly before window_start yield NoSamples.
        let window_start = now.saturating_sub(window_secs);
        let outside = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![
                    CapacitySample {
                        at_unix: window_start.saturating_sub(1),
                        value: 50,
                    },
                    CapacitySample {
                        at_unix: now.saturating_add(future_skew),
                        value: 90,
                    },
                ],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            outside.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // Exact staleness boundary: age == stale_after_secs is Measured; age == stale_after_secs + 1 is Stale.
        let at_edge = now.saturating_sub(stale_after_secs);
        let fresh = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: at_edge,
                    value: 40,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert!(fresh.is_available());

        let past_edge = at_edge.saturating_sub(1);
        let stale = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: past_edge,
                    value: 40,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(past_edge),
            }
        );
    }

    #[test]
    fn prop_shared_newest_instant_picks_maximum_reading(
        cap in 1u64..100_000,
        now in 10_000u64..500_000,
        vals in prop::collection::vec(0u64..150_000, 1..8),
    ) {
        let thresholds = HonestyThresholds::default();
        let samples: Vec<CapacitySample> = vals
            .iter()
            .map(|&value| CapacitySample { at_unix: now, value })
            .collect();
        let distinct_count = vals.iter().copied().collect::<BTreeSet<u64>>().len();
        let max_val = vals.iter().copied().max().unwrap_or(0);

        let res = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::Members,
                cap,
                samples,
            },
            now,
            &thresholds,
        );
        let Some(m) = res.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };
        prop_assert_eq!(m.current, max_val);
        prop_assert_eq!(m.samples_used, distinct_count);
        prop_assert_eq!(m.trend, None);
    }

    #[test]
    fn prop_reasons_ordering_and_level_coherence(
        cap in 1u64..100_000,
        now in 200_000u64..1_000_000,
        raw_points in prop::collection::vec((0u64..3_500, 0u64..130_000), 1..10),
    ) {
        let thresholds = HonestyThresholds::default();
        let samples: Vec<CapacitySample> = raw_points
            .iter()
            .map(|&(dt, value)| CapacitySample {
                at_unix: now.saturating_sub(dt),
                value,
            })
            .collect();

        let res = forecast(
            &CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap,
                samples,
            },
            now,
            &thresholds,
        );
        let Some(m) = res.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };

        // Level and reasons must stay coherent.
        prop_assert_eq!(m.level == CapacityLevel::Ok, m.reasons.is_empty());
        prop_assert_eq!(m.level.requires_attention(), !m.reasons.is_empty());

        let expected_level = m
            .reasons
            .iter()
            .copied()
            .map(reason_level)
            .max()
            .unwrap_or(CapacityLevel::Ok);
        prop_assert_eq!(m.level, expected_level);

        // No duplicate reasons and sorted most-urgent-first.
        let unique: BTreeSet<LevelReason> = m.reasons.iter().copied().collect();
        prop_assert_eq!(unique.len(), m.reasons.len());
        let mut sorted = m.reasons.clone();
        sorted.sort_by_key(|r| (std::cmp::Reverse(reason_level(*r)), *r));
        prop_assert_eq!(&m.reasons, &sorted);

        if m.current >= cap {
            prop_assert_eq!(m.remaining, 0);
            prop_assert_eq!(m.eta_secs, Some(0));
            prop_assert_eq!(m.level, CapacityLevel::AtCap);
            prop_assert_eq!(&m.reasons, &vec![LevelReason::AtCap]);
            prop_assert!(m.used_permille >= 1_000);
        } else {
            prop_assert_eq!(m.remaining, cap - m.current);
        }
    }

    #[test]
    fn prop_capacity_report_order_most_urgent_and_json_contract(
        now in 100_000u64..1_000_000,
        v_members in 0u64..120,
        v_storage in 0u64..120,
        fan_out_cap in prop_oneof![Just(0u64), Just(100u64)],
    ) {
        let thresholds = HonestyThresholds::default();
        // Deliberately pass dimensions in reverse order.
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: fan_out_cap,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: 50,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: v_storage,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: v_members,
                }],
            },
        ];

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(
            report.dimensions.iter().map(|d| d.dimension).collect::<Vec<_>>(),
            vec![
                CapacityDimension::Members,
                CapacityDimension::StorageBytes,
                CapacityDimension::FanOut,
            ]
        );
        prop_assert_eq!(report.has_unavailable(), fan_out_cap == 0);
        prop_assert_eq!(report.unavailable().count(), usize::from(fan_out_cap == 0));
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(|d| d.level())
        );

        for dim in [
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ] {
            prop_assert_eq!(report.dimension(dim).map(|d| d.dimension), Some(dim));
        }

        let Ok(json_val) = serde_json::to_value(&report) else {
            return Err(TestCaseError::fail("CapacityReport JSON serialization failed"));
        };
        prop_assert_eq!(json_val["schema"].as_str(), Some(CAPACITY_REPORT_SCHEMA));
        prop_assert_eq!(json_val["dimensions"].as_array().map(Vec::len), Some(3));
    }

    #[test]
    fn prop_sub_unit_per_day_rising_slope_has_zero_per_day_with_finite_eta(
        days in 2u64..10,
        headroom in 1u64..50,
    ) {
        let now = 5_000_000u64;
        let span = days.saturating_mul(DAY_SECS);
        let thresholds = HonestyThresholds {
            window_secs: span.saturating_add(60),
            stale_after_secs: 60,
            ..HonestyThresholds::default()
        };
        let curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap: 10u64.saturating_add(headroom),
            samples: vec![
                CapacitySample {
                    at_unix: now.saturating_sub(span),
                    value: 9,
                },
                CapacitySample {
                    at_unix: now,
                    value: 10,
                },
            ],
        };
        let res = forecast(&curve, now, &thresholds);
        let Some(m) = res.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };
        // +1 unit over >= 2 days rounds down to 0/day while still reporting Rising and exact ETA.
        prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: 0 }));
        prop_assert_eq!(m.eta_secs, Some(headroom.saturating_mul(span)));
    }
}

#[test]
fn edge_case_wire_names_saturation_and_duplicate_dimensions() {
    assert_eq!(CapacityDimension::Members.as_str(), "members");
    assert_eq!(CapacityDimension::StorageBytes.as_str(), "storage_bytes");
    assert_eq!(CapacityDimension::FanOut.as_str(), "fan_out");

    assert_eq!(CapacityLevel::Ok.as_str(), "ok");
    assert_eq!(CapacityLevel::Watch.as_str(), "watch");
    assert_eq!(CapacityLevel::Warn.as_str(), "warn");
    assert_eq!(CapacityLevel::AtCap.as_str(), "at_cap");

    // Extreme over-cap value saturates used_permille to u32::MAX without overflowing.
    let thresholds = HonestyThresholds::default();
    let extreme = forecast(
        &CapacityCurve {
            dimension: CapacityDimension::StorageBytes,
            cap: 1,
            samples: vec![CapacitySample {
                at_unix: 10_000,
                value: u64::MAX,
            }],
        },
        10_000,
        &thresholds,
    );
    if let Some(m) = extreme.measured() {
        assert_eq!(m.used_permille, u32::MAX);
        assert_eq!(m.remaining, 0);
        assert_eq!(m.level, CapacityLevel::AtCap);
    } else {
        assert!(extreme.is_available());
    }

    // Duplicate curves for the same dimension are both kept in `report.dimensions`
    // (documented in PROPOSED_ISSUES.md).
    let dup_report = capacity_report(
        &[
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: 10_000,
                    value: 10,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: 10_000,
                    value: 100,
                }],
            },
        ],
        10_000,
        &thresholds,
    );
    assert_eq!(dup_report.dimensions.len(), 2);
    assert_eq!(dup_report.highest_level(), Some(CapacityLevel::AtCap));
}
