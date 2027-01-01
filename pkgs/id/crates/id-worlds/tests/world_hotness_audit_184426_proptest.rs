//! Property-based and boundary audit tests for `id_worlds::world::hotness`.
//!
//! Audited source: `pkgs/id/crates/id-worlds/src/world/hotness.rs`
//! Run telemetry: model=Gemini (generic only), UTC=2026-12-30T00:44:26Z,
//! America/Chicago=2026-12-29T18:44:26-06:00.
//!
//! Covers overflow-free `u128` command-rate floor division and counter
//! rollbacks, clock-rollback vs. zero-elapsed-time asymmetry between
//! `QueueGrowth` and `CommandRate`, non-monotonic queue-dip behavior,
//! independent `JournalLatency` evaluation, deterministic stable tie-breaking
//! order in `HotnessReport::fired`, `HotnessThresholds::is_valid()` inverted
//! bounds, and `HotnessSample::from_snapshot` isolation from
//! `actor_queue_depth_max`.

use id_worlds::world::MetricsSnapshot;
use id_worlds::world::hotness::{
    HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use proptest::prelude::*;

fn signal_push_rank(signal: HotnessSignal) -> u8 {
    match signal {
        HotnessSignal::QueueGrowth => 0,
        HotnessSignal::CommandLatency => 1,
        HotnessSignal::JournalLatency => 2,
        HotnessSignal::CommandRate => 3,
    }
}

fn make_sample(
    at_ms: u64,
    commands_total: u64,
    queue_depth: u64,
    command_p95_us: Option<u64>,
    journal_p95_us: Option<u64>,
) -> HotnessSample {
    HotnessSample {
        at_ms,
        commands_total,
        queue_depth,
        command_p95_us,
        journal_p95_us,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// When `last.at_ms < first.at_ms` (clock rollback across window endpoints),
    /// `checked_sub` disables both `QueueGrowth` and `CommandRate` even if
    /// `queue_depth` increased strictly monotonically and `commands_total`
    /// jumped, while `CommandLatency` and `JournalLatency` remain unaffected.
    #[test]
    fn clock_rollback_disables_rate_and_queue_without_affecting_latencies(
        last_at_ms in 0u64..1_000_000_000,
        rollback_ms in 1u64..1_000_000,
        mid_at_ms in any::<u64>(),
        base_q in 0u64..1_000_000,
        step1 in 1u64..1_000,
        step2 in 1u64..1_000,
        cmd_delta in 1u64..10_000_000,
        cmd_hot in any::<bool>(),
        journal_crit in any::<bool>(),
    ) {
        let first_at_ms = last_at_ms.saturating_add(rollback_ms);
        prop_assume!(first_at_ms > last_at_ms);

        let thresholds = HotnessThresholds::default();
        let cmd_p95 = if cmd_hot {
            Some(thresholds.command_latency_warning_us)
        } else {
            Some(thresholds.command_latency_warning_us.saturating_sub(1))
        };
        let journal_p95 = if journal_crit {
            Some(thresholds.journal_latency_critical_us)
        } else {
            None
        };

        let samples = vec![
            make_sample(first_at_ms, 0, base_q, cmd_p95, journal_p95),
            make_sample(mid_at_ms, cmd_delta / 2, base_q + step1, cmd_p95, journal_p95),
            make_sample(last_at_ms, cmd_delta, base_q + step1 + step2, cmd_p95, journal_p95),
        ];

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, 3);
        prop_assert!(!report.has_signal(HotnessSignal::QueueGrowth));
        prop_assert!(!report.has_signal(HotnessSignal::CommandRate));

        let expected_cmd = if cmd_hot {
            Some(HotnessBand::Warning)
        } else {
            None
        };
        let expected_journal = if journal_crit {
            Some(HotnessBand::Critical)
        } else {
            None
        };
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), expected_cmd);
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), expected_journal);
    }

    /// When `last.at_ms == first.at_ms` (`elapsed_ms == 0`), `CommandRate`
    /// never fires, whereas `QueueGrowth` still fires `Warning` whenever
    /// `last.queue_depth > first.queue_depth` (and `Critical` when
    /// `queue_growth_critical_min_span_ms == 0` with monotonic growth meeting
    /// `queue_growth_critical_min_delta`).
    #[test]
    fn zero_elapsed_time_disables_command_rate_but_allows_queue_growth(
        at_ms in any::<u64>(),
        mid_at_ms in any::<u64>(),
        first_cmds in any::<u64>(),
        last_cmds in any::<u64>(),
        base_q in 0u64..1_000_000,
        step1 in 1u64..500,
        step2 in 1u64..500,
        allow_zero_span_crit in any::<bool>(),
    ) {
        let mut thresholds = HotnessThresholds::default();
        thresholds.queue_growth_critical_min_delta = step1 + step2;
        thresholds.queue_growth_critical_min_span_ms = if allow_zero_span_crit { 0 } else { 1 };

        let samples = vec![
            make_sample(at_ms, first_cmds, base_q, None, None),
            make_sample(mid_at_ms, first_cmds, base_q + step1, None, None),
            make_sample(at_ms, last_cmds, base_q + step1 + step2, None, None),
        ];

        let report = evaluate(&samples, &thresholds);
        prop_assert!(!report.has_signal(HotnessSignal::CommandRate));
        let expected_q = if allow_zero_span_crit {
            HotnessBand::Critical
        } else {
            HotnessBand::Warning
        };
        prop_assert_eq!(report.band_for(HotnessSignal::QueueGrowth), Some(expected_q));
        prop_assert_eq!(report.band, expected_q);
        prop_assert!(report.is_hot());
    }

    /// `command_rate_band` uses overflow-free `u128` floor-division arithmetic
    /// across the full `u64` domain, returns `None` on counter rollback or zero
    /// ceiling, and enforces exact integer percentage cutoffs (`>= 70` Critical,
    /// `>= 40` Warning, `<= 39` Healthy).
    #[test]
    fn command_rate_u128_floor_division_and_counter_rollback_are_overflow_free(
        first_cmds in any::<u64>(),
        last_cmds in any::<u64>(),
        first_at_ms in 0u64..(u64::MAX / 2),
        elapsed_ms in 1u64..(u64::MAX / 2),
        ceiling in prop_oneof![
            Just(0u64),
            1u64..100_000,
            (u64::MAX - 1_000)..=u64::MAX,
        ],
    ) {
        let last_at_ms = first_at_ms + elapsed_ms;
        let mid_at_ms = first_at_ms + (elapsed_ms / 2);

        let mut thresholds = HotnessThresholds::default();
        thresholds.command_rate_ceiling_per_minute = ceiling;

        let samples = vec![
            make_sample(first_at_ms, first_cmds, 0, None, None),
            make_sample(mid_at_ms, first_cmds, 0, None, None),
            make_sample(last_at_ms, last_cmds, 0, None, None),
        ];

        let report = evaluate(&samples, &thresholds);
        let expected = if ceiling == 0 {
            None
        } else {
            let commands = last_cmds.saturating_sub(first_cmds);
            let num = u128::from(commands)
                .saturating_mul(60_000)
                .saturating_mul(100);
            let den = u128::from(elapsed_ms).saturating_mul(u128::from(ceiling));
            let rate_pct = num / den;
            if rate_pct >= 70 {
                Some(HotnessBand::Critical)
            } else if rate_pct >= 40 {
                Some(HotnessBand::Warning)
            } else {
                None
            }
        };

        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected);
        if last_cmds <= first_cmds {
            prop_assert!(!report.has_signal(HotnessSignal::CommandRate));
        }
    }

    /// Exercises a 4-sample window combining a non-monotonic queue dip that
    /// ticks up at the final sample (`QueueGrowth::Warning`, never `Critical`),
    /// independent `CommandLatency` and `JournalLatency` evaluation, stable
    /// descending-band sort order with deterministic push-order tie-breaking,
    /// and lossless JSON round-tripping of `HotnessReport`.
    #[test]
    fn journal_latency_independence_queue_dip_warning_and_stable_tie_order(
        first_q in 1u64..1_000,
        end_bump in 1u64..500,
        cmd_tier in 0u8..4,
        journal_tier in 0u8..4,
        rate_tier in 0u8..3,
    ) {
        let thresholds = HotnessThresholds::default();

        // Map tier: 0 = None, 1 = below warning, 2 = warning, 3 = critical.
        let map_lat = |tier: u8, warn: u64, crit: u64| -> (Option<u64>, Option<HotnessBand>) {
            match tier {
                0 => (None, None),
                1 => (Some(warn.saturating_sub(1)), None),
                2 => (Some(warn), Some(HotnessBand::Warning)),
                _ => (Some(crit), Some(HotnessBand::Critical)),
            }
        };

        let (cmd_p95, expected_cmd) = map_lat(
            cmd_tier,
            thresholds.command_latency_warning_us,
            thresholds.command_latency_critical_us,
        );
        let (journal_p95, expected_journal) = map_lat(
            journal_tier,
            thresholds.journal_latency_warning_us,
            thresholds.journal_latency_critical_us,
        );

        // 60_000 ms window with ceiling = 6_000/min -> commands == rate_pct * 60.
        let end_cmds = match rate_tier {
            0 => 2_399, // 39.98% -> floor 39 -> None
            1 => 2_400, // 40.00% -> Warning
            _ => 4_200, // 70.00% -> Critical
        };
        let expected_rate = match rate_tier {
            0 => None,
            1 => Some(HotnessBand::Warning),
            _ => Some(HotnessBand::Critical),
        };

        // Queue dips to 0 in middle samples, then ends strictly above first_q.
        let samples = vec![
            make_sample(1_000, 0, first_q, cmd_p95, journal_p95),
            make_sample(21_000, end_cmds / 3, 0, cmd_p95, journal_p95),
            make_sample(41_000, (end_cmds * 2) / 3, 0, cmd_p95, journal_p95),
            make_sample(61_000, end_cmds, first_q + end_bump, cmd_p95, journal_p95),
        ];

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, 4);
        prop_assert_eq!(
            report.band_for(HotnessSignal::QueueGrowth),
            Some(HotnessBand::Warning)
        );
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), expected_cmd);
        prop_assert_eq!(
            report.band_for(HotnessSignal::JournalLatency),
            expected_journal
        );
        prop_assert_eq!(report.band_for(HotnessSignal::CommandRate), expected_rate);

        // Verify descending band order and deterministic push-order tie-breaking.
        for pair in report.fired.windows(2) {
            let left = &pair[0];
            let right = &pair[1];
            prop_assert!(left.band >= right.band);
            if left.band == right.band {
                prop_assert!(signal_push_rank(left.signal) < signal_push_rank(right.signal));
            }
        }

        let max_band = report
            .fired
            .first()
            .map_or(HotnessBand::Healthy, |f| f.band);
        prop_assert_eq!(report.band, max_band);
        prop_assert_eq!(report.is_healthy(), !report.is_hot());
        prop_assert_eq!(report.band.is_critical(), report.band == HotnessBand::Critical);

        let encoded = serde_json::to_string(&report)
            .map_err(|err| TestCaseError::fail(format!("serialize HotnessReport: {err}")))?;
        let decoded: HotnessReport = serde_json::from_str(&encoded)
            .map_err(|err| TestCaseError::fail(format!("deserialize HotnessReport: {err}")))?;
        prop_assert_eq!(decoded, report);
    }
}

#[test]
fn from_snapshot_ignores_actor_queue_depth_max_and_preserves_gauge()
-> Result<(), Box<dyn std::error::Error>> {
    let mut s1 = MetricsSnapshot::default();
    s1.actor_queue_depth = 2;
    s1.actor_queue_depth_max = 10;

    let mut s2 = MetricsSnapshot::default();
    s2.actor_queue_depth = 2;
    s2.actor_queue_depth_max = 10_000;

    let mut s3 = MetricsSnapshot::default();
    s3.actor_queue_depth = 2;
    s3.actor_queue_depth_max = u64::MAX;

    let samples = [
        HotnessSample::from_snapshot(0, &s1),
        HotnessSample::from_snapshot(30_000, &s2),
        HotnessSample::from_snapshot(60_000, &s3),
    ];

    for sample in &samples {
        assert_eq!(sample.queue_depth, 2);
        assert_eq!(sample.commands_total, 0);
        assert_eq!(sample.command_p95_us, None);
        assert_eq!(sample.journal_p95_us, None);
    }

    let report = evaluate(&samples, &HotnessThresholds::default());
    assert!(report.is_healthy());
    assert!(!report.is_hot());
    assert!(report.fired.is_empty());
    assert_eq!(report.band.as_str(), "healthy");

    let json = serde_json::to_string(&report)?;
    let round_trip: HotnessReport = serde_json::from_str(&json)?;
    assert_eq!(round_trip, report);
    Ok(())
}

#[test]
fn thresholds_is_valid_and_inverted_bounds_contract() {
    let default = HotnessThresholds::default();
    assert!(default.is_valid());

    // min_samples == 0 fails is_valid(), yet evaluate() still guards empty slices
    // and evaluates latency on a 1-sample window without firing queue/rate rules.
    let mut zero_min = default.clone();
    zero_min.min_samples = 0;
    assert!(!zero_min.is_valid());
    let empty_report = evaluate(&[], &zero_min);
    assert!(empty_report.is_healthy());
    assert_eq!(empty_report.samples, 0);

    let single = [make_sample(
        1_000,
        50_000,
        99,
        Some(zero_min.command_latency_critical_us),
        None,
    )];
    let single_report = evaluate(&single, &zero_min);
    assert_eq!(single_report.samples, 1);
    assert_eq!(
        single_report.band_for(HotnessSignal::CommandLatency),
        Some(HotnessBand::Critical)
    );
    assert!(!single_report.has_signal(HotnessSignal::QueueGrowth));
    assert!(!single_report.has_signal(HotnessSignal::CommandRate));

    // Inverted latency bounds (warning > critical) fail is_valid(), yet
    // evaluate() still promotes Critical via latency_band_from_flags(false, true).
    let mut inverted = default;
    inverted.command_latency_warning_us = 100_000;
    inverted.command_latency_critical_us = 20_000;
    assert!(!inverted.is_valid());

    let window = [
        make_sample(0, 0, 0, Some(30_000), None),
        make_sample(30_000, 0, 0, Some(30_000), None),
        make_sample(60_000, 0, 0, Some(30_000), None),
    ];
    let inv_report = evaluate(&window, &inverted);
    assert_eq!(
        inv_report.band_for(HotnessSignal::CommandLatency),
        Some(HotnessBand::Critical)
    );
    assert_eq!(inv_report.band, HotnessBand::Critical);
}
