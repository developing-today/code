//! Property-based invariant tests for `capacity_honesty` (#20785).
//!
//! Exercises `forecast` unavailability guards (`NoCap`, `NoSamples`, `Stale`),
//! sample permutation/dedup invariance, `remaining`/`level` consistency, and
//! `capacity_report` canonical dimension ordering and `most_urgent` /
//! `highest_level` / `has_unavailable` accessors.

use id_worlds::capacity_honesty::{
    CAPACITY_REPORT_SCHEMA, CapacityCurve, CapacityDimension, CapacityLevel, CapacitySample,
    ForecastStatus, HonestyThresholds, UnavailableReason, capacity_report, forecast,
};
use proptest::prelude::*;

fn dimension_strategy() -> impl Strategy<Value = CapacityDimension> {
    prop_oneof![
        Just(CapacityDimension::Members),
        Just(CapacityDimension::StorageBytes),
        Just(CapacityDimension::FanOut),
    ]
}

fn curve_strategy() -> impl Strategy<Value = CapacityCurve> {
    (
        dimension_strategy(),
        0_u64..10_000_u64,
        prop::collection::vec((0_u64..200_000_u64, 0_u64..12_000_u64), 0..20),
    )
        .prop_map(|(dimension, cap, pairs)| CapacityCurve {
            dimension,
            cap,
            samples: pairs
                .into_iter()
                .map(|(at_unix, value)| CapacitySample { at_unix, value })
                .collect(),
        })
}

proptest! {
    #[test]
    fn forecast_unavailability_guards_and_permutation_invariance(
        mut curve in curve_strategy(),
        now in 0_u64..200_000_u64,
    ) {
        let thresholds = HonestyThresholds::default();

        // Zero cap always reports Unavailable(NoCap).
        let mut no_cap = curve.clone();
        no_cap.cap = 0;
        let nc = forecast(&no_cap, now, &thresholds);
        prop_assert!(!nc.is_available());
        prop_assert_eq!(nc.level(), None);
        prop_assert!(matches!(
            nc.status,
            ForecastStatus::Unavailable {
                reason: UnavailableReason::NoCap,
                measured_at_unix: None,
            }
        ), "assertion failed");

        // No samples in window always reports Unavailable(NoSamples).
        if curve.cap > 0 {
            let mut empty = curve.clone();
            empty.samples.clear();
            let ns = forecast(&empty, now, &thresholds);
            prop_assert!(matches!(
                ns.status,
                ForecastStatus::Unavailable {
                    reason: UnavailableReason::NoSamples,
                    measured_at_unix: None,
                }
            ), "assertion failed");
        }

        let res = forecast(&curve, now, &thresholds);
        prop_assert_eq!(res.dimension, curve.dimension);
        prop_assert_eq!(res.cap, curve.cap);

        // Input order permutation invariance.
        curve.samples.reverse();
        let rev = forecast(&curve, now, &thresholds);
        prop_assert_eq!(&res, &rev);

        // Measured invariants: remaining = cap.saturating_sub(current), AtCap iff current >= cap.
        if let Some(m) = res.measured() {
            prop_assert!(res.is_available());
            prop_assert_eq!(m.remaining, curve.cap.saturating_sub(m.current));
            prop_assert_eq!(m.level == CapacityLevel::AtCap, m.current >= curve.cap);
            prop_assert_eq!(m.level.requires_attention(), m.level != CapacityLevel::Ok);
            prop_assert!(m.measured_at_unix <= now);
            prop_assert!(now.saturating_sub(m.measured_at_unix) <= thresholds.stale_after_secs);
            prop_assert!(m.samples_used >= 1);
        }
    }

    #[test]
    fn capacity_report_schema_ordering_and_urgency_accessors(
        curves in prop::collection::vec(curve_strategy(), 0..8),
        now in 0_u64..200_000_u64,
    ) {
        let thresholds = HonestyThresholds::default();
        let report = capacity_report(&curves, now, &thresholds);

        prop_assert_eq!(report.schema, CAPACITY_REPORT_SCHEMA);
        prop_assert_eq!(report.generated_at_unix, now);
        prop_assert_eq!(report.thresholds, thresholds);
        prop_assert_eq!(report.dimensions.len(), curves.len());

        // Dimensions are sorted by CapacityDimension ordinal.
        for pair in report.dimensions.windows(2) {
            prop_assert!(pair[0].dimension <= pair[1].dimension);
        }

        // highest_level matches max over measured levels.
        let expected_max = report.dimensions.iter().filter_map(|d| d.level()).max();
        prop_assert_eq!(report.highest_level(), expected_max);
        prop_assert_eq!(
            report.most_urgent().and_then(|d| d.level()),
            expected_max
        );

        // has_unavailable matches unavailable().count() > 0.
        let unavail_count = report.unavailable().count();
        prop_assert_eq!(report.has_unavailable(), unavail_count > 0);
        prop_assert_eq!(
            unavail_count,
            report.dimensions.iter().filter(|d| !d.is_available()).count()
        );
    }
}
