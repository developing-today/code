//! Property-based tests for `world::hotness` (`Refs #20785`).
//!
//! Covers sustained hotness window evaluation invariants: minimum-sample
//! guard, worst-first fired-signal sorting, band/helper consistency,
//! latency and command-rate threshold classification, and JSON round-trips.

use id_worlds::world::hotness::{
    HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn sample_strategy() -> impl Strategy<Value = HotnessSample> {
    (
        0_u64..10_000_000_u64,
        0_u64..1_000_000_u64,
        0_u64..500_u64,
        prop::option::of(0_u64..100_000_u64),
        prop::option::of(0_u64..30_000_u64),
    )
        .prop_map(
            |(at_ms, commands_total, queue_depth, command_p95_us, journal_p95_us)| HotnessSample {
                at_ms,
                commands_total,
                queue_depth,
                command_p95_us,
                journal_p95_us,
            },
        )
}

proptest! {
    #[test]
    fn evaluate_returns_healthy_when_below_min_samples(
        min_samples in 1_usize..8_usize,
        raw_samples in prop::collection::vec(sample_strategy(), 0..7),
    ) {
        let len = raw_samples.len().min(min_samples.saturating_sub(1));
        let samples = &raw_samples[..len];
        let thresholds = HotnessThresholds {
            min_samples,
            ..HotnessThresholds::default()
        };
        prop_assert!(thresholds.is_valid());

        let report = evaluate(samples, &thresholds);
        prop_assert_eq!(report.band, HotnessBand::Healthy);
        prop_assert!(report.is_healthy());
        prop_assert!(!report.is_hot());
        prop_assert!(report.fired.is_empty());
        prop_assert_eq!(report.samples, samples.len());
    }

    #[test]
    fn evaluate_report_invariants_and_worst_first_ordering(
        mut samples in prop::collection::vec(sample_strategy(), 0..12),
    ) {
        samples.sort_by_key(|s| s.at_ms);
        let thresholds = HotnessThresholds::default();
        let report = evaluate(&samples, &thresholds);

        prop_assert_eq!(report.samples, samples.len());
        prop_assert_eq!(report.is_healthy(), report.fired.is_empty());
        prop_assert_eq!(report.is_hot(), !report.is_healthy());
        prop_assert_eq!(
            report.band,
            report.fired.first().map_or(HotnessBand::Healthy, |f| f.band)
        );

        for pair in report.fired.windows(2) {
            prop_assert!(pair[0].band >= pair[1].band);
        }

        for sig in [
            HotnessSignal::CommandRate,
            HotnessSignal::QueueGrowth,
            HotnessSignal::CommandLatency,
            HotnessSignal::JournalLatency,
        ] {
            prop_assert_eq!(report.has_signal(sig), report.band_for(sig).is_some());
        }

        // JSON serialization round-trip preserves exact report.
        let encoded = match serde_json::to_string(&report) {
            Ok(json) => json,
            Err(err) => return Err(TestCaseError::fail(format!("serialize failed: {err}"))),
        };
        let decoded: HotnessReport = match serde_json::from_str(&encoded) {
            Ok(rep) => rep,
            Err(err) => return Err(TestCaseError::fail(format!("deserialize failed: {err}"))),
        };
        prop_assert_eq!(decoded, report);
    }

    #[test]
    fn evaluate_latency_and_command_rate_thresholds(
        cmd_p95 in 0_u64..80_000_u64,
        journal_p95 in 0_u64..20_000_u64,
        commands_in_one_min in 0_u64..6_000_u64,
    ) {
        let thresholds = HotnessThresholds::default();
        let samples = vec![
            HotnessSample {
                at_ms: 1_000,
                commands_total: 100,
                queue_depth: 5,
                command_p95_us: Some(cmd_p95),
                journal_p95_us: Some(journal_p95),
            },
            HotnessSample {
                at_ms: 31_000,
                commands_total: 100_u64.saturating_add(commands_in_one_min / 2),
                queue_depth: 5,
                command_p95_us: Some(cmd_p95),
                journal_p95_us: Some(journal_p95),
            },
            HotnessSample {
                at_ms: 61_000,
                commands_total: 100_u64.saturating_add(commands_in_one_min),
                queue_depth: 5,
                command_p95_us: Some(cmd_p95),
                journal_p95_us: Some(journal_p95),
            },
        ];

        let report = evaluate(&samples, &thresholds);

        let expected_cmd_band = if cmd_p95 >= thresholds.command_latency_critical_us {
            Some(HotnessBand::Critical)
        } else if cmd_p95 >= thresholds.command_latency_warning_us {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), expected_cmd_band);

        let expected_journal_band = if journal_p95 >= thresholds.journal_latency_critical_us {
            Some(HotnessBand::Critical)
        } else if journal_p95 >= thresholds.journal_latency_warning_us {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), expected_journal_band);

        let rate_pct = u128::from(commands_in_one_min)
            .saturating_mul(100)
            / u128::from(thresholds.command_rate_ceiling_per_minute);
        let expected_rate_band = if rate_pct >= 70 {
            Some(HotnessBand::Critical)
        } else if rate_pct >= 40 {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected_rate_band);
    }

    #[test]
    fn hotness_band_ordering_and_labels(
        _dummy in 0_u8..1_u8,
    ) {
        prop_assert!(HotnessBand::Healthy < HotnessBand::Warning);
        prop_assert!(HotnessBand::Warning < HotnessBand::Critical);
        prop_assert_eq!(HotnessBand::Healthy.as_str(), "healthy");
        prop_assert_eq!(HotnessBand::Warning.as_str(), "warning");
        prop_assert_eq!(HotnessBand::Critical.as_str(), "critical");
        prop_assert!(HotnessBand::Critical.is_critical());
        prop_assert!(HotnessBand::Critical.is_hot());
        prop_assert!(!HotnessBand::Warning.is_critical());
    }
}
