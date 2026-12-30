//! Property-based audit tests for `id_worlds::world::hotness`.
//!
//! Verifies `HotnessBand` ordering and helpers, minimum-window guarding,
//! sustained latency-band evaluation, queue-growth and `u128` command-rate
//! invariants (including clock-rollback and zero-elapsed boundaries),
//! worst-first signal sorting, and JSON serde round-trips.

use id_worlds::world::hotness::{
    HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn arb_band() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn arb_sample_tuple() -> impl Strategy<Value = (u64, u64, u64, Option<u64>, Option<u64>)> {
    (
        0_u64..1_000_000,
        0_u64..500_000,
        0_u64..200,
        prop::option::of(0_u64..120_000),
        prop::option::of(0_u64..30_000),
    )
}

proptest! {
    #[test]
    fn hotness_band_ordering_helpers_and_serde(band in arb_band()) {
        prop_assert!(HotnessBand::Healthy < HotnessBand::Warning);
        prop_assert!(HotnessBand::Warning < HotnessBand::Critical);

        prop_assert_eq!(band.is_healthy(), band == HotnessBand::Healthy);
        prop_assert_eq!(band.is_hot(), band != HotnessBand::Healthy);
        prop_assert_eq!(band.is_critical(), band == HotnessBand::Critical);

        let expected_str = match band {
            HotnessBand::Healthy => "healthy",
            HotnessBand::Warning => "warning",
            HotnessBand::Critical => "critical",
        };
        prop_assert_eq!(band.as_str(), expected_str);

        let Ok(json) = serde_json::to_string(&band) else {
            return Err(TestCaseError::fail("HotnessBand failed to serialize"));
        };
        let Ok(back) = serde_json::from_str::<HotnessBand>(&json) else {
            return Err(TestCaseError::fail("HotnessBand failed to deserialize"));
        };
        prop_assert_eq!(back, band);
    }

    #[test]
    fn evaluate_short_window_or_empty_is_always_healthy(
        min_samples in 1_usize..6,
        count in 0_usize..6,
    ) {
        let mut thresholds = HotnessThresholds::default();
        thresholds.min_samples = min_samples;

        let mut samples = Vec::with_capacity(count);
        for idx in 0..count {
            let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
            samples.push(HotnessSample {
                at_ms: idx_u64.saturating_mul(60_000),
                commands_total: idx_u64.saturating_mul(10_000),
                queue_depth: idx_u64.saturating_mul(50),
                command_p95_us: Some(100_000),
                journal_p95_us: Some(100_000),
            });
        }

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, count);
        if count == 0 || count < min_samples {
            prop_assert!(report.is_healthy());
            prop_assert!(!report.is_hot());
            prop_assert!(report.fired.is_empty());
        }
    }

    #[test]
    fn evaluate_latency_bands_require_every_sample_and_match_thresholds(
        cmd_p95s in prop::collection::vec(prop::option::of(0_u64..80_000), 3..6),
        journal_p95s in prop::collection::vec(prop::option::of(0_u64..20_000), 3..6),
    ) {
        let thresholds = HotnessThresholds::default();
        let len = cmd_p95s.len().min(journal_p95s.len());
        let mut samples = Vec::with_capacity(len);
        for idx in 0..len {
            let idx_u64 = u64::try_from(idx).unwrap_or(u64::MAX);
            samples.push(HotnessSample {
                at_ms: idx_u64.saturating_mul(30_000),
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: cmd_p95s[idx],
                journal_p95_us: journal_p95s[idx],
            });
        }

        let report = evaluate(&samples, &thresholds);
        let cmd_all_crit = samples
            .iter()
            .all(|s| s.command_p95_us.is_some_and(|v| v >= thresholds.command_latency_critical_us));
        let cmd_all_warn = samples
            .iter()
            .all(|s| s.command_p95_us.is_some_and(|v| v >= thresholds.command_latency_warning_us));
        let expected_cmd = if cmd_all_crit {
            Some(HotnessBand::Critical)
        } else if cmd_all_warn {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), expected_cmd);
        prop_assert_eq!(report.has_signal(HotnessSignal::CommandLatency), expected_cmd.is_some());

        let j_all_crit = samples
            .iter()
            .all(|s| s.journal_p95_us.is_some_and(|v| v >= thresholds.journal_latency_critical_us));
        let j_all_warn = samples
            .iter()
            .all(|s| s.journal_p95_us.is_some_and(|v| v >= thresholds.journal_latency_warning_us));
        let expected_j = if j_all_crit {
            Some(HotnessBand::Critical)
        } else if j_all_warn {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), expected_j);
        prop_assert_eq!(report.has_signal(HotnessSignal::JournalLatency), expected_j.is_some());
    }

    #[test]
    fn evaluate_queue_growth_command_rate_and_sorting_invariants(
        raw in prop::collection::vec(arb_sample_tuple(), 3..6),
        ceiling in 0_u64..12_000,
    ) {
        let mut thresholds = HotnessThresholds::default();
        thresholds.command_rate_ceiling_per_minute = ceiling;

        let samples: Vec<HotnessSample> = raw
            .into_iter()
            .map(|(at_ms, commands_total, queue_depth, command_p95_us, journal_p95_us)| {
                HotnessSample {
                    at_ms,
                    commands_total,
                    queue_depth,
                    command_p95_us,
                    journal_p95_us,
                }
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, samples.len());

        // Worst-first ordering and top-level band invariant
        for pair in report.fired.windows(2) {
            prop_assert!(pair[0].band >= pair[1].band);
        }
        let expected_top = report.fired.first().map_or(HotnessBand::Healthy, |f| f.band);
        prop_assert_eq!(report.band, expected_top);

        let Some(first) = samples.first() else {
            return Err(TestCaseError::fail("non-empty sample slice had no first"));
        };
        let Some(last) = samples.last() else {
            return Err(TestCaseError::fail("non-empty sample slice had no last"));
        };

        // QueueGrowth reference check
        let monotonic = samples.windows(2).all(|w| w[1].queue_depth > w[0].queue_depth);
        let expected_queue = last.at_ms.checked_sub(first.at_ms).and_then(|elapsed_ms| {
            if monotonic
                && last.queue_depth.saturating_sub(first.queue_depth)
                    >= thresholds.queue_growth_critical_min_delta
                && elapsed_ms >= thresholds.queue_growth_critical_min_span_ms
            {
                Some(HotnessBand::Critical)
            } else if last.queue_depth > first.queue_depth {
                Some(HotnessBand::Warning)
            } else {
                None
            }
        });
        prop_assert_eq!(report.band_for(HotnessSignal::QueueGrowth), expected_queue);

        // CommandRate reference check
        let expected_rate = last.at_ms.checked_sub(first.at_ms).and_then(|elapsed_ms| {
            if elapsed_ms == 0 || ceiling == 0 {
                return None;
            }
            let commands = last.commands_total.saturating_sub(first.commands_total);
            let num = u128::from(commands)
                .saturating_mul(60_000)
                .saturating_mul(100);
            let den = u128::from(elapsed_ms).saturating_mul(u128::from(ceiling));
            let pct = num / den;
            if pct >= 70 {
                Some(HotnessBand::Critical)
            } else if pct >= 40 {
                Some(HotnessBand::Warning)
            } else {
                None
            }
        });
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected_rate);

        // Report JSON round-trip
        let Ok(json) = serde_json::to_string(&report) else {
            return Err(TestCaseError::fail("HotnessReport failed to serialize"));
        };
        let Ok(back) = serde_json::from_str::<HotnessReport>(&json) else {
            return Err(TestCaseError::fail("HotnessReport failed to deserialize"));
        };
        prop_assert_eq!(back, report);
    }

    #[test]
    fn hotness_thresholds_is_valid_invariant(
        min_samples in 0_usize..5,
        cmd_warn in 0_u64..100_000,
        cmd_crit in 0_u64..100_000,
        j_warn in 0_u64..100_000,
        j_crit in 0_u64..100_000,
    ) {
        let mut t = HotnessThresholds::default();
        t.min_samples = min_samples;
        t.command_latency_warning_us = cmd_warn;
        t.command_latency_critical_us = cmd_crit;
        t.journal_latency_warning_us = j_warn;
        t.journal_latency_critical_us = j_crit;

        let expected = min_samples >= 1 && cmd_warn <= cmd_crit && j_warn <= j_crit;
        prop_assert_eq!(t.is_valid(), expected);
    }
}
