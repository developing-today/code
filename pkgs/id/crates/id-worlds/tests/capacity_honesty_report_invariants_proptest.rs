//! Property-based tests for `capacity_honesty` forecasting and report ordering invariants.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, UnavailableReason, capacity_report, forecast,
};
use proptest::prelude::*;

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

proptest! {
    #[test]
    fn unavailable_reasons_for_zero_cap_out_of_window_and_stale_samples(
        dim in arb_dimension(),
        now in 100_000_u64..10_000_000,
        cap in 1_u64..1_000_000,
        val in 0_u64..1_000_000,
        stale_extra in 1_u64..10_000,
    ) {
        let thresholds = HonestyThresholds {
            window_secs: 86_400,
            stale_after_secs: 3_600,
            ..HonestyThresholds::default()
        };

        // Zero cap -> Unavailable(NoCap).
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
        prop_assert_eq!(
            no_cap.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        );

        // Only future or pre-window samples -> Unavailable(NoSamples).
        let out_of_window = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![
                    CapacitySample {
                        at_unix: now.saturating_add(1),
                        value: val,
                    },
                    CapacitySample {
                        at_unix: now.saturating_sub(thresholds.window_secs).saturating_sub(1),
                        value: val,
                    },
                ],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            out_of_window.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoSamples,
                measured_at_unix: None,
            }
        );

        // In-window sample older than stale_after_secs -> Unavailable(Stale).
        let stale_at = now
            .saturating_sub(thresholds.stale_after_secs)
            .saturating_sub(stale_extra.min(thresholds.window_secs.saturating_sub(thresholds.stale_after_secs).saturating_sub(1)));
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

    #[test]
    fn forecast_is_permutation_invariant_and_uses_max_burst_at_newest_instant(
        dim in arb_dimension(),
        now in 200_000_u64..10_000_000,
        cap in 10_u64..1_000_000,
        offsets in prop::collection::vec((0_u64..3_000, 0_u64..1_200_000), 1..12),
        burst_a in 0_u64..1_200_000,
        burst_b in 0_u64..1_200_000,
    ) {
        let thresholds = HonestyThresholds::default();
        let mut forward: Vec<CapacitySample> = offsets
            .iter()
            .map(|&(ago, value)| CapacitySample {
                at_unix: now.saturating_sub(ago),
                value,
            })
            .collect();
        // Add two samples at the exact newest instant `now`.
        forward.push(CapacitySample { at_unix: now, value: burst_a });
        forward.push(CapacitySample { at_unix: now, value: burst_b });

        let mut reversed = forward.clone();
        reversed.reverse();

        let f1 = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: forward,
            },
            now,
            &thresholds,
        );
        let f2 = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: reversed,
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(&f1, &f2);
        prop_assert!(f1.is_available());

        if let Some(measured) = f1.measured() {
            let expected_max = offsets
                .iter()
                .filter(|&&(ago, _)| ago == 0)
                .map(|&(_, v)| v)
                .chain([burst_a, burst_b])
                .max()
                .unwrap_or(0);
            prop_assert_eq!(measured.current, expected_max);
            prop_assert_eq!(measured.remaining, cap.saturating_sub(expected_max));
            prop_assert_eq!(measured.measured_at_unix, now);

            if expected_max >= cap {
                prop_assert_eq!(measured.level, CapacityLevel::AtCap);
                prop_assert_eq!(measured.eta_secs, Some(0));
                prop_assert!(measured.reasons.contains(&LevelReason::AtCap));
            } else {
                prop_assert_ne!(measured.level, CapacityLevel::AtCap);
            }
        }
    }

    #[test]
    fn capacity_report_sorts_dimensions_and_tracks_highest_level(
        now in 200_000_u64..10_000_000,
        val_m in 0_u64..200,
        val_s in 0_u64..200,
        val_f in 0_u64..200,
    ) {
        let thresholds = HonestyThresholds::default();
        let curves = vec![
            CapacityCurve {
                dimension: CapacityDimension::FanOut,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: val_f }],
            },
            CapacityCurve {
                dimension: CapacityDimension::StorageBytes,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: val_s }],
            },
            CapacityCurve {
                dimension: CapacityDimension::Members,
                cap: 100,
                samples: vec![CapacitySample { at_unix: now, value: val_m }],
            },
        ];

        let report = capacity_report(&curves, now, &thresholds);
        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert!(!report.has_unavailable());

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
            report.most_urgent().and_then(id_worlds::capacity_honesty::DimensionForecast::level)
        );
    }
}
