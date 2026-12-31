//! Property-based edge-case tests for [`id_worlds::capacity_honesty`].
//!
//! Exercises unavailability rules (`NoCap`, `NoSamples`, `Stale`), sample
//! permutation and exact-duplicate invariance, same-second burst selection,
//! linear trend and ETA arithmetic, level/reason ordering invariants, and
//! multi-dimension `capacity_report` ordering and JSON schema output.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;

const BASE_NOW: u64 = 1_800_000_000;
const DAY: u64 = 86_400;

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

proptest! {
    #[test]
    fn unavailable_conditions_never_report_zero_usage(
        dim in arb_dimension(),
        cap in 1_u64..=1_000_000,
        val in 0_u64..=1_000_000,
        future_offset in 1_u64..=10_000,
        stale_extra in 1_u64..=10_000,
    ) {
        let thresholds = HonestyThresholds::default();

        // Zero cap -> NoCap, even with fresh samples.
        let zero_cap = CapacityCurve {
            dimension: dim,
            cap: 0,
            samples: vec![CapacitySample {
                at_unix: BASE_NOW,
                value: val,
            }],
        };
        let res_no_cap = forecast(&zero_cap, BASE_NOW, &thresholds);
        prop_assert!(!res_no_cap.is_available());
        prop_assert_eq!(res_no_cap.level(), None);
        prop_assert_eq!(
            res_no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Only future samples -> NoSamples.
        let future_only = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![CapacitySample {
                at_unix: BASE_NOW + future_offset,
                value: val,
            }],
        };
        prop_assert_eq!(
            forecast(&future_only, BASE_NOW, &thresholds).status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // Only samples older than window -> NoSamples.
        let outside_window = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![CapacitySample {
                at_unix: BASE_NOW - thresholds.window_secs - 1,
                value: val,
            }],
        };
        prop_assert_eq!(
            forecast(&outside_window, BASE_NOW, &thresholds).status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // Newest sample inside window but older than stale_after_secs -> Stale.
        let stale_at = BASE_NOW - thresholds.stale_after_secs - stale_extra.min(thresholds.window_secs - thresholds.stale_after_secs);
        let stale_curve = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![CapacitySample {
                at_unix: stale_at,
                value: val,
            }],
        };
        prop_assert_eq!(
            forecast(&stale_curve, BASE_NOW, &thresholds).status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(stale_at),
            }
        );
    }

    #[test]
    fn sample_order_invariance_dedup_and_same_second_burst(
        dim in arb_dimension(),
        cap in 10_u64..=100_000,
        earlier_val in 0_u64..=100_000,
        burst_a in 0_u64..=100_000,
        burst_b in 0_u64..=100_000,
        future_val in 0_u64..=100_000,
        dup_count in 1_usize..=8,
    ) {
        let thresholds = HonestyThresholds::default();
        let base_samples = vec![
            CapacitySample {
                at_unix: BASE_NOW - DAY,
                value: earlier_val,
            },
            CapacitySample {
                at_unix: BASE_NOW - 60,
                value: burst_a,
            },
            CapacitySample {
                at_unix: BASE_NOW - 60,
                value: burst_b,
            },
            CapacitySample {
                at_unix: BASE_NOW + 120,
                value: future_val,
            },
        ];

        let mut permuted = base_samples.clone();
        permuted.reverse();
        for _ in 0..dup_count {
            permuted.push(base_samples[0]);
            permuted.push(base_samples[1]);
        }

        let f_base = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: base_samples,
            },
            BASE_NOW,
            &thresholds,
        );
        let f_perm = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: permuted,
            },
            BASE_NOW,
            &thresholds,
        );

        prop_assert_eq!(&f_base, &f_perm);
        if let Some(m) = f_base.measured() {
            prop_assert_eq!(m.current, burst_a.max(burst_b));
            prop_assert_eq!(m.measured_at_unix, BASE_NOW - 60);
            prop_assert_eq!(m.remaining, cap.saturating_sub(m.current));
        } else {
            return Err(TestCaseError::fail("expected measured forecast"));
        }
    }

    #[test]
    fn linear_trend_eta_and_level_invariants(
        cap in 100_u64..=100_000,
        start_val in 0_u64..=50_000,
        rate_per_day in 0_u64..=2_000,
        days in 1_u64..=10,
        falling in any::<bool>(),
    ) {
        let thresholds = HonestyThresholds::default();
        let samples: Vec<CapacitySample> = (0..=days)
            .map(|step| {
                let at_unix = BASE_NOW - (days - step) * DAY;
                let value = if falling {
                    start_val + (days - step) * rate_per_day
                } else {
                    start_val + step * rate_per_day
                };
                CapacitySample { at_unix, value }
            })
            .collect();

        let curve = CapacityCurve {
            dimension: CapacityDimension::Members,
            cap,
            samples,
        };
        let res = forecast(&curve, BASE_NOW, &thresholds);
        let Some(m) = res.measured() else {
            return Err(TestCaseError::fail("expected measured forecast"));
        };

        let expected_current = if falling {
            start_val
        } else {
            start_val + days * rate_per_day
        };
        prop_assert_eq!(m.current, expected_current);
        prop_assert_eq!(m.remaining, cap.saturating_sub(expected_current));

        let expected_permille =
            u32::try_from(u128::from(expected_current) * 1000 / u128::from(cap))
                .unwrap_or(u32::MAX);
        prop_assert_eq!(m.used_permille, expected_permille);

        if rate_per_day == 0 {
            prop_assert_eq!(m.trend, Some(Trend::Flat));
        } else if falling {
            prop_assert_eq!(m.trend, Some(Trend::Falling { per_day: rate_per_day }));
        } else {
            prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: rate_per_day }));
        }

        if expected_current >= cap {
            prop_assert_eq!(m.eta_secs, Some(0));
            prop_assert_eq!(m.level, CapacityLevel::AtCap);
            prop_assert_eq!(&m.reasons, &[LevelReason::AtCap]);
            prop_assert!(m.level.requires_attention());
        } else if rate_per_day == 0 || falling {
            prop_assert_eq!(m.eta_secs, None);
        } else {
            let num = u128::from(m.remaining) * u128::from(DAY);
            let den = u128::from(rate_per_day);
            let expected_eta = u64::try_from(num.div_ceil(den)).unwrap_or(u64::MAX);
            prop_assert_eq!(m.eta_secs, Some(expected_eta));
        }

        // Level agrees with reasons.
        if m.level == CapacityLevel::Ok {
            prop_assert!(m.reasons.is_empty());
            prop_assert!(!m.level.requires_attention());
        } else {
            prop_assert!(!m.reasons.is_empty());
            prop_assert!(m.level.requires_attention());
        }
    }

    #[test]
    fn capacity_report_orders_dimensions_and_tracks_urgency(
        members_val in 0_u64..=120,
        storage_available in any::<bool>(),
        fanout_val in 0_u64..=120,
    ) {
        let thresholds = HonestyThresholds::default();
        let curves = [
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW - 30,
                    value: fanout_val,
                }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: if storage_available {
                    vec![CapacitySample {
                        at_unix: BASE_NOW - 30,
                        value: 10,
                    }]
                } else {
                    Vec::new()
                },
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample {
                    at_unix: BASE_NOW - 30,
                    value: members_val,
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
        prop_assert_eq!(report.has_unavailable(), !storage_available);
        prop_assert_eq!(report.unavailable().count(), usize::from(!storage_available));
        prop_assert!(report.dimension(CapacityDimension::Members).is_some());
        prop_assert_eq!(
            report.highest_level(),
            report.most_urgent().and_then(|d| d.level())
        );

        let serialized = serde_json::to_value(&report);
        prop_assert!(serialized.is_ok());
    }
}
