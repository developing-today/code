//! Complementary property-based edge-case tests for `id_worlds::capacity_honesty` (Refs #20785).

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, LevelReason, Trend, UnavailableReason, capacity_report,
    forecast,
};
use proptest::prelude::*;

const SECONDS_PER_DAY: u64 = 86_400;

fn arb_dimension() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

fn reason_level(reason: LevelReason) -> CapacityLevel {
    match reason {
        LevelReason::AtCap => CapacityLevel::AtCap,
        LevelReason::UsedAboveWarn | LevelReason::EtaWithinWarnHorizon => CapacityLevel::Warn,
        LevelReason::UsedAboveWatch | LevelReason::EtaWithinWatchHorizon => CapacityLevel::Watch,
    }
}

fn arb_ordered_thresholds() -> impl Strategy<Value = HonestyThresholds> {
    (
        100u32..=850,
        100u32..=990,
        60u64..=SECONDS_PER_DAY * 14,
        60u64..=SECONDS_PER_DAY * 60,
        3_600u64..=SECONDS_PER_DAY * 90,
        60u64..=3_600,
    )
        .prop_map(|(w_p, r_p, r_h, w_h, window_secs, stale_after_secs)| {
            let (watch_permille, warn_permille) = if w_p <= r_p { (w_p, r_p) } else { (r_p, w_p) };
            let (warn_horizon_secs, watch_horizon_secs) =
                if r_h <= w_h { (r_h, w_h) } else { (w_h, r_h) };
            HonestyThresholds {
                watch_permille,
                warn_permille,
                warn_horizon_secs,
                watch_horizon_secs,
                window_secs,
                stale_after_secs,
            }
        })
}

proptest! {
    /// Exact window start (`now - window_secs`) is inclusive while one second
    /// earlier is excluded; exact staleness boundary (`now - stale_after_secs`)
    /// is measured while one second older is `Stale`.
    #[test]
    fn exact_window_and_staleness_boundaries(
        dim in arb_dimension(),
        cap in 10u64..=1_000_000,
        now in 10_000_000u64..=2_000_000_000,
        window_secs in 7_200u64..=SECONDS_PER_DAY * 30,
        stale_after_secs in 60u64..=3_600,
        older_val in 0u64..=500_000,
        current_val in 0u64..=500_000,
    ) {
        let thresholds = HonestyThresholds {
            window_secs,
            stale_after_secs,
            ..HonestyThresholds::default()
        };

        // Window boundary: at `now - window_secs` included; at `now - window_secs - 1` excluded.
        let on_boundary = CapacitySample {
            at_unix: now.saturating_sub(window_secs),
            value: older_val,
        };
        let outside_boundary = CapacitySample {
            at_unix: now.saturating_sub(window_secs.saturating_add(1)),
            value: older_val.saturating_add(1),
        };
        let fresh = CapacitySample {
            at_unix: now,
            value: current_val,
        };

        let fc_in = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![on_boundary, fresh],
            },
            now,
            &thresholds,
        );
        let fc_in_plus_out = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![outside_boundary, on_boundary, fresh],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(&fc_in, &fc_in_plus_out);
        let measured_in = fc_in
            .measured()
            .ok_or_else(|| TestCaseError::fail("fresh sample must produce Measured"))?;
        prop_assert_eq!(measured_in.samples_used, 2);

        // Staleness boundary: exact `stale_after_secs` age is Measured; +1s is Stale.
        let at_stale_edge = now.saturating_sub(stale_after_secs);
        let fc_edge = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![CapacitySample {
                    at_unix: at_stale_edge,
                    value: current_val,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert!(fc_edge.is_available());

        let past_stale_edge = now.saturating_sub(stale_after_secs.saturating_add(1));
        let fc_stale = forecast(
            &CapacityCurve {
                dimension: dim,
                cap,
                samples: vec![CapacitySample {
                    at_unix: past_stale_edge,
                    value: current_val,
                }],
            },
            now,
            &thresholds,
        );
        prop_assert_eq!(
            fc_stale.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::Stale,
                measured_at_unix: Some(past_stale_edge),
            }
        );
    }

    /// Two-point strictly rising ramps match exact ceiling ETA and truncated
    /// per-day rate arithmetic without spurious intermediate overflow.
    #[test]
    fn two_point_linear_ramp_exact_gcd_eta_and_per_day_rate(
        dim in arb_dimension(),
        now in 10_000_000u64..=2_000_000_000,
        dt in 1u64..=SECONDS_PER_DAY,
        dv in 1u64..=1_000_000,
        v0 in 0u64..=1_000_000,
        remaining in 1u64..=10_000_000,
    ) {
        let v1 = v0.saturating_add(dv);
        let cap = v1.saturating_add(remaining);
        let thresholds = HonestyThresholds {
            window_secs: SECONDS_PER_DAY * 30,
            stale_after_secs: 3_600,
            ..HonestyThresholds::default()
        };
        let curve = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now.saturating_sub(dt),
                    value: v0,
                },
                CapacitySample {
                    at_unix: now,
                    value: v1,
                },
            ],
        };
        let fc = forecast(&curve, now, &thresholds);
        let m = fc
            .measured()
            .ok_or_else(|| TestCaseError::fail("rising two-point curve must be Measured"))?;

        let expected_per_day = u64::try_from(
            u128::from(dv) * u128::from(SECONDS_PER_DAY) / u128::from(dt),
        )
        .unwrap_or(u64::MAX);
        let expected_eta = u64::try_from(
            (u128::from(remaining) * u128::from(dt)).div_ceil(u128::from(dv)),
        )
        .unwrap_or(u64::MAX);

        prop_assert_eq!(m.trend, Some(Trend::Rising { per_day: expected_per_day }));
        prop_assert_eq!(m.eta_secs, Some(expected_eta));
        prop_assert_eq!(m.remaining, remaining);
    }

    /// `reasons` is always strictly sorted by descending severity then enum
    /// order, contains no duplicates, and its maximum severity equals `level`.
    #[test]
    fn reasons_are_sorted_by_severity_and_level_matches_max_reason(
        dim in arb_dimension(),
        cap in 1u64..=1_000_000,
        now in 10_000_000u64..=2_000_000_000,
        dt in 1u64..=3_600,
        v0 in 0u64..=1_200_000,
        v1 in 0u64..=1_200_000,
        thresholds in arb_ordered_thresholds(),
    ) {
        let curve = CapacityCurve {
            dimension: dim,
            cap,
            samples: vec![
                CapacitySample {
                    at_unix: now.saturating_sub(dt),
                    value: v0,
                },
                CapacitySample {
                    at_unix: now,
                    value: v1,
                },
            ],
        };
        let fc = forecast(&curve, now, &thresholds);
        let m = fc
            .measured()
            .ok_or_else(|| TestCaseError::fail("fresh curve with nonzero cap must be Measured"))?;

        for pair in m.reasons.windows(2) {
            let left = (std::cmp::Reverse(reason_level(pair[0])), pair[0]);
            let right = (std::cmp::Reverse(reason_level(pair[1])), pair[1]);
            prop_assert!(
                left < right,
                "reasons must be strictly sorted by (Reverse(level), reason): {:?}",
                m.reasons
            );
        }

        let expected_level = m
            .reasons
            .iter()
            .map(|r| reason_level(*r))
            .max()
            .unwrap_or(CapacityLevel::Ok);
        prop_assert_eq!(m.level, expected_level);
        prop_assert_eq!(m.level.requires_attention(), m.level != CapacityLevel::Ok);
    }

    /// `CapacityReport::most_urgent` breaks equal-severity ties by canonical
    /// `CapacityDimension` order, `dimension()` lookups are symmetric, and
    /// empty curve slices produce an empty, available report.
    #[test]
    fn report_most_urgent_breaks_ties_by_dimension_order_and_lookup_is_symmetric(
        now in 1_000_000u64..=2_000_000_000,
        value in 0u64..=1_200,
    ) {
        let thresholds = HonestyThresholds::default();
        let make_curve = |dimension| CapacityCurve {
            dimension,
            cap: 1_000,
            samples: vec![CapacitySample { at_unix: now, value }],
        };

        // All three tied -> Members wins even when supplied last.
        let full = capacity_report(
            &[
                make_curve(CapacityDimension::FanOut),
                make_curve(CapacityDimension::StorageBytes),
                make_curve(CapacityDimension::Members),
            ],
            now,
            &thresholds,
        );
        let urgent = full
            .most_urgent()
            .ok_or_else(|| TestCaseError::fail("full report must have a most_urgent entry"))?;
        prop_assert_eq!(urgent.dimension, CapacityDimension::Members);
        for dim in [
            CapacityDimension::Members,
            CapacityDimension::StorageBytes,
            CapacityDimension::FanOut,
        ] {
            let entry = full
                .dimension(dim)
                .ok_or_else(|| TestCaseError::fail("included dimension must be found"))?;
            prop_assert_eq!(entry.dimension, dim);
        }

        // Only FanOut and StorageBytes tied -> StorageBytes wins.
        let partial = capacity_report(
            &[
                make_curve(CapacityDimension::FanOut),
                make_curve(CapacityDimension::StorageBytes),
            ],
            now,
            &thresholds,
        );
        let partial_urgent = partial
            .most_urgent()
            .ok_or_else(|| TestCaseError::fail("partial report must have a most_urgent entry"))?;
        prop_assert_eq!(partial_urgent.dimension, CapacityDimension::StorageBytes);
        prop_assert!(partial.dimension(CapacityDimension::Members).is_none());

        // Empty slice -> canonical empty report.
        let empty = capacity_report(&[], now, &thresholds);
        prop_assert_eq!(empty.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert!(empty.dimensions.is_empty());
        prop_assert!(empty.most_urgent().is_none());
        prop_assert!(empty.highest_level().is_none());
        prop_assert!(!empty.has_unavailable());
    }

    /// Extreme values against `cap = 1` saturate `used_permille` to `u32::MAX`
    /// without panicking and immediately report `AtCap` with `eta_secs == Some(0)`.
    #[test]
    fn used_permille_saturates_without_overflow_on_extreme_values(
        dim in arb_dimension(),
        now in 1_000_000u64..=2_000_000_000,
        offset in 0u64..=10_000,
    ) {
        let extreme = u64::MAX.saturating_sub(offset);
        let thresholds = HonestyThresholds::default();
        let fc = forecast(
            &CapacityCurve {
                dimension: dim,
                cap: 1,
                samples: vec![CapacitySample {
                    at_unix: now,
                    value: extreme,
                }],
            },
            now,
            &thresholds,
        );
        let m = fc
            .measured()
            .ok_or_else(|| TestCaseError::fail("extreme value with cap=1 must be Measured"))?;
        prop_assert_eq!(m.used_permille, u32::MAX);
        prop_assert_eq!(m.remaining, 0);
        prop_assert_eq!(m.level, CapacityLevel::AtCap);
        prop_assert_eq!(m.eta_secs, Some(0));
        prop_assert_eq!(m.reasons.clone(), vec![LevelReason::AtCap]);
    }
}

#[test]
fn canonical_dimension_and_level_tags_are_distinct_and_non_empty() {
    let dims = [
        CapacityDimension::Members.as_str(),
        CapacityDimension::StorageBytes.as_str(),
        CapacityDimension::FanOut.as_str(),
    ];
    for (idx, tag) in dims.iter().enumerate() {
        assert!(!tag.is_empty());
        for other in &dims[idx + 1..] {
            assert_ne!(tag, other);
        }
    }

    let levels = [
        CapacityLevel::Ok.as_str(),
        CapacityLevel::Watch.as_str(),
        CapacityLevel::Warn.as_str(),
        CapacityLevel::AtCap.as_str(),
    ];
    for (idx, tag) in levels.iter().enumerate() {
        assert!(!tag.is_empty());
        for other in &levels[idx + 1..] {
            assert_ne!(tag, other);
        }
    }
}
