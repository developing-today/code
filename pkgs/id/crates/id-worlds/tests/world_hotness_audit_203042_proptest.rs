//! Property-based audit tests for `id_worlds::world::hotness` (`evaluate`,
//! `HotnessBand`, `HotnessSample`, `HotnessThresholds`, `HotnessReport`).
//!
//! Covers band predicates and JSON roundtrips, minimum sample gating, structural
//! report invariants, sustained latency evaluation, monotonic queue growth bands,
//! and integer command-rate ceiling thresholds (Refs #20785).

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn arb_sample() -> impl Strategy<Value = HotnessSample> {
    (
        0u64..10_000_000,
        0u64..10_000_000,
        0u64..1_000,
        prop::option::of(0u64..200_000),
        prop::option::of(0u64..50_000),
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

fn arb_valid_thresholds() -> impl Strategy<Value = HotnessThresholds> {
    (
        0u64..50_000,
        0u64..50_000,
        0u64..50_000,
        0u64..20_000,
        0u64..20_000,
        1u64..100,
        0u64..120_000,
        1usize..8,
    )
        .prop_map(
            |(
                ceiling,
                cmd_w,
                cmd_extra,
                j_w,
                j_extra,
                q_delta,
                q_span,
                min_samples,
            )| HotnessThresholds {
                command_rate_ceiling_per_minute: ceiling,
                command_latency_warning_us: cmd_w,
                command_latency_critical_us: cmd_w.saturating_add(cmd_extra),
                journal_latency_warning_us: j_w,
                journal_latency_critical_us: j_w.saturating_add(j_extra),
                queue_growth_critical_min_delta: q_delta,
                queue_growth_critical_min_span_ms: q_span,
                min_samples,
            },
        )
}

proptest! {
    #[test]
    fn band_predicates_and_json_roundtrip_hold(idx in 0usize..3) {
        let bands = [HotnessBand::Healthy, HotnessBand::Warning, HotnessBand::Critical];
        let band = bands[idx];

        prop_assert_eq!(band.is_healthy(), !band.is_hot());
        if band.is_critical() {
            prop_assert!(band.is_hot());
        }
        let encoded = serde_json::to_string(&band);
        prop_assert!(encoded.is_ok());
        if let Ok(json) = encoded {
            prop_assert_eq!(&json, &format!("\"{}\"", band.as_str()));
            let decoded: Result<HotnessBand, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(band));
        }
    }

    #[test]
    fn windows_shorter_than_min_samples_are_always_healthy(
        samples in prop::collection::vec(arb_sample(), 0..6),
        extra in 1usize..6,
    ) {
        let thresholds = HotnessThresholds {
            min_samples: samples.len().saturating_add(extra),
            ..HotnessThresholds::default()
        };
        let report = evaluate(&samples, &thresholds);
        prop_assert!(report.is_healthy());
        prop_assert!(!report.is_hot());
        prop_assert!(report.fired.is_empty());
        prop_assert_eq!(report.band, HotnessBand::Healthy);
        prop_assert_eq!(report.samples, samples.len());
    }

    #[test]
    fn report_structural_invariants_hold_for_arbitrary_windows(
        samples in prop::collection::vec(arb_sample(), 0..12),
        thresholds in arb_valid_thresholds(),
    ) {
        prop_assert!(thresholds.is_valid());
        let report = evaluate(&samples, &thresholds);

        prop_assert_eq!(report.samples, samples.len());
        prop_assert!(report.fired.len() <= 4);
        prop_assert_eq!(report.is_healthy(), report.fired.is_empty());
        prop_assert_eq!(report.is_hot(), !report.fired.is_empty());

        for pair in report.fired.windows(2) {
            prop_assert!(pair[0].band >= pair[1].band);
        }

        let expected_band = report
            .fired
            .first()
            .map_or(HotnessBand::Healthy, |f| f.band);
        prop_assert_eq!(report.band, expected_band);

        let all_signals = [
            HotnessSignal::CommandRate,
            HotnessSignal::QueueGrowth,
            HotnessSignal::CommandLatency,
            HotnessSignal::JournalLatency,
        ];
        for sig in all_signals {
            let count = report.fired.iter().filter(|f| f.signal == sig).count();
            prop_assert!(count <= 1);
            prop_assert_eq!(report.has_signal(sig), count == 1);
            prop_assert_eq!(report.band_for(sig).is_some(), count == 1);
        }
    }

    #[test]
    fn sustained_command_latency_requires_every_sample_above_bound(
        warn in 10u64..10_000,
        crit_extra in 10u64..50_000,
        len in 3usize..8,
        dip_idx in 0usize..8,
    ) {
        let crit = warn.saturating_add(crit_extra);
        let thresholds = HotnessThresholds {
            command_latency_warning_us: warn,
            command_latency_critical_us: crit,
            min_samples: 3,
            ..HotnessThresholds::default()
        };

        // All critical -> CommandLatency is Critical.
        let crit_samples: Vec<HotnessSample> = (0..len)
            .map(|i| HotnessSample {
                at_ms: u64::try_from(i).unwrap_or(0).saturating_mul(1_000),
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: Some(crit),
                journal_p95_us: None,
            })
            .collect();
        let crit_report = evaluate(&crit_samples, &thresholds);
        prop_assert_eq!(
            crit_report.band_for(HotnessSignal::CommandLatency),
            Some(HotnessBand::Critical)
        );

        // One sample drops to warn (< crit) -> Warning.
        let mut warn_samples = crit_samples.clone();
        let pos = dip_idx % len;
        warn_samples[pos].command_p95_us = Some(warn);
        let warn_report = evaluate(&warn_samples, &thresholds);
        prop_assert_eq!(
            warn_report.band_for(HotnessSignal::CommandLatency),
            Some(HotnessBand::Warning)
        );

        // One sample drops below warn or becomes None -> does not fire.
        let mut healthy_samples = crit_samples;
        healthy_samples[pos].command_p95_us = Some(warn.saturating_sub(1));
        let healthy_report = evaluate(&healthy_samples, &thresholds);
        prop_assert_eq!(healthy_report.band_for(HotnessSignal::CommandLatency), None);

        healthy_samples[pos].command_p95_us = None;
        let none_report = evaluate(&healthy_samples, &thresholds);
        prop_assert_eq!(none_report.band_for(HotnessSignal::CommandLatency), None);
    }

    #[test]
    fn queue_growth_distinguishes_critical_warning_and_non_growing(
        base_depth in 0u64..500,
        step in 5u64..50,
        span_ms in 60_000u64..300_000,
    ) {
        let thresholds = HotnessThresholds {
            queue_growth_critical_min_delta: step.saturating_mul(2),
            queue_growth_critical_min_span_ms: span_ms,
            min_samples: 3,
            ..HotnessThresholds::default()
        };

        // Strictly monotonic over sufficient span and delta -> Critical.
        let monotonic = vec![
            HotnessSample {
                at_ms: 0,
                commands_total: 0,
                queue_depth: base_depth,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: span_ms / 2,
                commands_total: 0,
                queue_depth: base_depth.saturating_add(step),
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: span_ms,
                commands_total: 0,
                queue_depth: base_depth.saturating_add(step.saturating_mul(2)),
                command_p95_us: None,
                journal_p95_us: None,
            },
        ];
        let crit_report = evaluate(&monotonic, &thresholds);
        prop_assert_eq!(
            crit_report.band_for(HotnessSignal::QueueGrowth),
            Some(HotnessBand::Critical)
        );

        // Flat middle breaks strict monotonicity, but last > first -> Warning.
        let mut non_mono = monotonic.clone();
        non_mono[1].queue_depth = base_depth;
        let warn_report = evaluate(&non_mono, &thresholds);
        prop_assert_eq!(
            warn_report.band_for(HotnessSignal::QueueGrowth),
            Some(HotnessBand::Warning)
        );

        // Reversed timestamps suppress QueueGrowth completely.
        let mut reversed = monotonic;
        reversed[0].at_ms = span_ms.saturating_add(10);
        let rev_report = evaluate(&reversed, &thresholds);
        prop_assert_eq!(rev_report.band_for(HotnessSignal::QueueGrowth), None);
    }

    #[test]
    fn command_rate_band_matches_integer_percentage_thresholds(
        ceiling in 100u64..20_000,
        elapsed_ms in 1_000u64..180_000,
        commands in 0u64..50_000,
    ) {
        let thresholds = HotnessThresholds {
            command_rate_ceiling_per_minute: ceiling,
            min_samples: 3,
            ..HotnessThresholds::default()
        };
        let samples = vec![
            HotnessSample {
                at_ms: 1_000,
                commands_total: 100,
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: 1_000u64.saturating_add(elapsed_ms / 2),
                commands_total: 100u64.saturating_add(commands / 2),
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
            HotnessSample {
                at_ms: 1_000u64.saturating_add(elapsed_ms),
                commands_total: 100u64.saturating_add(commands),
                queue_depth: 0,
                command_p95_us: None,
                journal_p95_us: None,
            },
        ];
        let report = evaluate(&samples, &thresholds);
        let rate_pct = (u128::from(commands) * 60_000 * 100)
            / (u128::from(elapsed_ms) * u128::from(ceiling));
        let expected = if rate_pct >= 70 {
            Some(HotnessBand::Critical)
        } else if rate_pct >= 40 {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected);
    }
}
