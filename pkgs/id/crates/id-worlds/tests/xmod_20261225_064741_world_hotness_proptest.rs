//! Property-based tests for `id_worlds::world::hotness` sustained-window
//! evaluation, signal ordering, spike immunity, and non-monotonic timestamp guards.

use id_worlds::world::hotness::{
    HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn healthy_sample(at_ms: u64) -> HotnessSample {
    HotnessSample {
        at_ms,
        commands_total: 0,
        queue_depth: 0,
        command_p95_us: Some(100),
        journal_p95_us: Some(100),
    }
}

proptest! {
    #[test]
    fn prop_short_window_always_healthy_and_serde_roundtrips(
        n in 0usize..=5usize,
        min_samples in 1usize..=8usize,
        queue_depth in 0u64..=10_000u64,
        p95_us in 0u64..=500_000u64,
    ) {
        let thresholds = HotnessThresholds {
            min_samples,
            ..HotnessThresholds::default()
        };
        prop_assert!(thresholds.is_valid());

        let samples: Vec<HotnessSample> = (0..n)
            .map(|i| HotnessSample {
                at_ms: (i as u64).saturating_mul(60_000),
                commands_total: (i as u64).saturating_mul(10_000),
                queue_depth: queue_depth.saturating_add((i as u64).saturating_mul(50)),
                command_p95_us: Some(p95_us),
                journal_p95_us: Some(p95_us),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, n);

        if n == 0 || n < min_samples {
            prop_assert!(report.is_healthy());
            prop_assert!(!report.is_hot());
            prop_assert_eq!(report.band, HotnessBand::Healthy);
            prop_assert!(report.fired.is_empty());
        } else {
            // Fired list is always sorted worst-first and report.band matches top entry.
            for pair in report.fired.windows(2) {
                prop_assert!(pair[0].band >= pair[1].band);
            }
            let expected_band = report.fired.first().map_or(HotnessBand::Healthy, |f| f.band);
            prop_assert_eq!(report.band, expected_band);
        }

        let Ok(json) = serde_json::to_string(&report) else {
            return Err(TestCaseError::fail("failed to serialize HotnessReport"));
        };
        let Ok(decoded): Result<HotnessReport, _> = serde_json::from_str(&json) else {
            return Err(TestCaseError::fail("failed to deserialize HotnessReport"));
        };
        prop_assert_eq!(decoded, report);
    }

    #[test]
    fn prop_single_latency_spike_never_fires_sustained_latency_signal(
        window_len in 3usize..=10usize,
        spike_idx_raw in 0usize..=10usize,
        spike_p95_us in 50_000u64..=1_000_000u64,
    ) {
        let thresholds = HotnessThresholds::default();
        let spike_idx = spike_idx_raw % window_len;

        let mut samples: Vec<HotnessSample> = (0..window_len)
            .map(|i| healthy_sample((i as u64).saturating_mul(30_000)))
            .collect();
        samples[spike_idx].command_p95_us = Some(spike_p95_us);
        samples[spike_idx].journal_p95_us = Some(spike_p95_us);

        let report = evaluate(&samples, &thresholds);
        prop_assert!(!report.has_signal(HotnessSignal::CommandLatency));
        prop_assert!(!report.has_signal(HotnessSignal::JournalLatency));
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), None);
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), None);
        prop_assert!(report.is_healthy());
    }

    #[test]
    fn prop_sustained_latency_bands_match_minimum_sample_in_window(
        cmd_latencies in proptest::collection::vec(0u64..=100_000u64, 3..=8),
        journal_latencies in proptest::collection::vec(0u64..=30_000u64, 3..=8),
    ) {
        let thresholds = HotnessThresholds::default();
        let len = cmd_latencies.len().min(journal_latencies.len());
        let samples: Vec<HotnessSample> = (0..len)
            .map(|i| HotnessSample {
                at_ms: (i as u64).saturating_mul(10_000),
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: Some(cmd_latencies[i]),
                journal_p95_us: Some(journal_latencies[i]),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);

        let min_cmd = cmd_latencies[..len].iter().copied().min().unwrap_or(0);
        let expected_cmd = if min_cmd >= thresholds.command_latency_critical_us {
            Some(HotnessBand::Critical)
        } else if min_cmd >= thresholds.command_latency_warning_us {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), expected_cmd);

        let min_journal = journal_latencies[..len].iter().copied().min().unwrap_or(0);
        let expected_journal = if min_journal >= thresholds.journal_latency_critical_us {
            Some(HotnessBand::Critical)
        } else if min_journal >= thresholds.journal_latency_warning_us {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), expected_journal);
    }

    #[test]
    fn prop_command_rate_and_backward_timestamp_guards(
        ceiling in 100u64..=20_000u64,
        elapsed_ms in 1_000u64..=300_000u64,
        commands in 0u64..=100_000u64,
    ) {
        let thresholds = HotnessThresholds {
            command_rate_ceiling_per_minute: ceiling,
            ..HotnessThresholds::default()
        };
        let t0 = 1_000_000u64;
        let samples = vec![
            HotnessSample {
                at_ms: t0,
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: t0 + elapsed_ms / 2,
                commands_total: commands / 2,
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: t0 + elapsed_ms,
                commands_total: commands,
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
        ];

        let report = evaluate(&samples, &thresholds);
        let rate_pct = u128::from(commands)
            .saturating_mul(60_000)
            .saturating_mul(100)
            / (u128::from(elapsed_ms).saturating_mul(u128::from(ceiling)));
        let expected_rate = if rate_pct >= 70 {
            Some(HotnessBand::Critical)
        } else if rate_pct >= 40 {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected_rate);

        // Reversed timestamps must suppress rate and queue signals cleanly without panicking.
        let reversed = vec![
            HotnessSample {
                at_ms: t0 + elapsed_ms,
                commands_total: 0,
                queue_depth: 1,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: t0 + elapsed_ms / 2,
                commands_total: commands / 2,
                queue_depth: 20,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: t0,
                commands_total: commands,
                queue_depth: 50,
                command_p95_us: None,
                journal_p95_us: None,
            },
        ];
        let rev_report = evaluate(&reversed, &thresholds);
        prop_assert_eq!(rev_report.band_for(HotnessSignal::CommandRate), None);
        prop_assert_eq!(rev_report.band_for(HotnessSignal::QueueGrowth), None);
    }
}
