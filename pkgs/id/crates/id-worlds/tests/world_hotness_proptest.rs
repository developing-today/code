//! Property-based tests for `id_worlds::world::hotness` (Refs #20785).

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn band_strategy() -> impl Strategy<Value = HotnessBand> {
    prop_oneof![
        Just(HotnessBand::Healthy),
        Just(HotnessBand::Warning),
        Just(HotnessBand::Critical),
    ]
}

fn sample_strategy() -> impl Strategy<Value = HotnessSample> {
    (
        0u64..=10_000_000u64,
        0u64..=1_000_000u64,
        0u64..=500u64,
        prop::option::of(0u64..=100_000u64),
        prop::option::of(0u64..=50_000u64),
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn hotness_band_predicates_and_json_roundtrip(band in band_strategy()) {
        prop_assert_eq!(band.is_healthy(), band == HotnessBand::Healthy);
        prop_assert_eq!(band.is_hot(), band != HotnessBand::Healthy);
        prop_assert_eq!(band.is_critical(), band == HotnessBand::Critical);

        let json = serde_json::to_string(&band)
            .map_err(|err| TestCaseError::fail(format!("serialize band failed: {err}")))?;
        prop_assert_eq!(json.as_str(), format!("\"{}\"", band.as_str()));

        let decoded: HotnessBand = serde_json::from_str(&json)
            .map_err(|err| TestCaseError::fail(format!("deserialize band failed: {err}")))?;
        prop_assert_eq!(decoded, band);
    }

    #[test]
    fn evaluate_short_window_is_always_healthy_and_empty(
        min_samples in 1usize..=6usize,
        raw_samples in prop::collection::vec(sample_strategy(), 0..=5),
    ) {
        let thresholds = HotnessThresholds {
            min_samples,
            ..HotnessThresholds::default()
        };
        prop_assert!(thresholds.is_valid());

        if raw_samples.len() < min_samples {
            let report = evaluate(&raw_samples, &thresholds);
            prop_assert!(report.is_healthy());
            prop_assert!(!report.is_hot());
            prop_assert!(report.fired.is_empty());
            prop_assert_eq!(report.samples, raw_samples.len());
        }
    }

    #[test]
    fn evaluate_latency_requires_sustained_breach_across_entire_window(
        cmd_warn in 100u64..=5_000u64,
        cmd_extra in 1u64..=5_000u64,
        jrn_warn in 50u64..=2_000u64,
        jrn_extra in 1u64..=2_000u64,
        len in 3usize..=8usize,
        dip_idx in 0usize..8usize,
    ) {
        let thresholds = HotnessThresholds {
            command_latency_warning_us: cmd_warn,
            command_latency_critical_us: cmd_warn + cmd_extra,
            journal_latency_warning_us: jrn_warn,
            journal_latency_critical_us: jrn_warn + jrn_extra,
            min_samples: 3,
            ..HotnessThresholds::default()
        };
        prop_assert!(thresholds.is_valid());

        let mut samples: Vec<HotnessSample> = (0..len)
            .map(|i| HotnessSample {
                at_ms: (i as u64) * 10_000,
                commands_total: 0,
                queue_depth: 5,
                command_p95_us: Some(thresholds.command_latency_critical_us),
                journal_p95_us: Some(thresholds.journal_latency_critical_us),
            })
            .collect();

        let crit_report = evaluate(&samples, &thresholds);
        prop_assert_eq!(
            crit_report.band_for(HotnessSignal::CommandLatency),
            Some(HotnessBand::Critical)
        );
        prop_assert_eq!(
            crit_report.band_for(HotnessSignal::JournalLatency),
            Some(HotnessBand::Critical)
        );

        let dip = dip_idx % len;
        samples[dip].command_p95_us = Some(cmd_warn);
        samples[dip].journal_p95_us = Some(jrn_warn);
        let warn_report = evaluate(&samples, &thresholds);
        prop_assert_eq!(
            warn_report.band_for(HotnessSignal::CommandLatency),
            Some(HotnessBand::Warning)
        );
        prop_assert_eq!(
            warn_report.band_for(HotnessSignal::JournalLatency),
            Some(HotnessBand::Warning)
        );

        samples[dip].command_p95_us = Some(cmd_warn - 1);
        samples[dip].journal_p95_us = None;
        let healthy_report = evaluate(&samples, &thresholds);
        prop_assert!(!healthy_report.has_signal(HotnessSignal::CommandLatency));
        prop_assert!(!healthy_report.has_signal(HotnessSignal::JournalLatency));
    }

    #[test]
    fn evaluate_queue_growth_and_command_rate_bands_and_ordering(
        base_queue in 0u64..=100u64,
        step_inc in 1u64..=20u64,
        step_ms in 1_000u64..=40_000u64,
        ceiling in 100u64..=10_000u64,
        pct_target in 0u64..=120u64,
    ) {
        let thresholds = HotnessThresholds {
            command_rate_ceiling_per_minute: ceiling,
            queue_growth_critical_min_delta: 10,
            queue_growth_critical_min_span_ms: 60_000,
            min_samples: 3,
            ..HotnessThresholds::default()
        };

        let elapsed_ms = step_ms * 3;
        let commands_delta = (u128::from(elapsed_ms) * u128::from(ceiling) * u128::from(pct_target))
            / (60_000u128 * 100u128);
        let commands_delta = u64::try_from(commands_delta)
            .map_err(|err| TestCaseError::fail(format!("commands_delta overflow: {err}")))?;

        let samples = vec![
            HotnessSample {
                at_ms: 0,
                commands_total: 100,
                queue_depth: base_queue,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: step_ms,
                commands_total: 100 + commands_delta / 3,
                queue_depth: base_queue + step_inc,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: step_ms * 2,
                commands_total: 100 + (commands_delta * 2) / 3,
                queue_depth: base_queue + step_inc * 2,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: elapsed_ms,
                commands_total: 100 + commands_delta,
                queue_depth: base_queue + step_inc * 3,
                command_p95_us: None,
                journal_p95_us: None,
            },
        ];

        let report = evaluate(&samples, &thresholds);
        let expected_queue = if step_inc * 3 >= thresholds.queue_growth_critical_min_delta
            && elapsed_ms >= thresholds.queue_growth_critical_min_span_ms
        {
            Some(HotnessBand::Critical)
        } else {
            Some(HotnessBand::Warning)
        };
        prop_assert_eq!(report.band_for(HotnessSignal::QueueGrowth), expected_queue);

        let actual_rate_pct = (u128::from(commands_delta) * 60_000u128 * 100u128)
            / (u128::from(elapsed_ms) * u128::from(ceiling));
        let expected_rate = if actual_rate_pct >= 70 {
            Some(HotnessBand::Critical)
        } else if actual_rate_pct >= 40 {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected_rate);

        // Fired signals must always be sorted worst-first and match report.band.
        for pair in report.fired.windows(2) {
            prop_assert!(pair[0].band >= pair[1].band);
        }
        let expected_overall = report
            .fired
            .first()
            .map_or(HotnessBand::Healthy, |f| f.band);
        prop_assert_eq!(report.band, expected_overall);
        prop_assert_eq!(report.samples, samples.len());
    }
}
