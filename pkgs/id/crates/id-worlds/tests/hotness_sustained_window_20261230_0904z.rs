//! Integration tests for sustained world hotness window evaluation (Refs #2275).

use id_worlds::world::hotness::{
    FiredSignal, HotnessBand, HotnessReport, HotnessSample, HotnessSignal, HotnessThresholds,
    evaluate,
};

fn sample(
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

#[test]
fn insufficient_samples_stay_healthy_without_vacuous_alerts() {
    let thresholds = HotnessThresholds::default();
    assert!(thresholds.is_valid());

    let empty = evaluate(&[], &thresholds);
    assert!(empty.is_healthy());
    assert!(!empty.is_hot());
    assert_eq!(empty.samples, 0);
    assert!(empty.fired.is_empty());

    let two_hot = [
        sample(0, 0, 5, Some(100_000), Some(50_000)),
        sample(60_000, 10_000, 50, Some(100_000), Some(50_000)),
    ];
    let report = evaluate(&two_hot, &thresholds);
    assert!(report.is_healthy());
    assert_eq!(report.samples, 2);
    assert!(report.fired.is_empty());

    let invalid = HotnessThresholds {
        command_latency_warning_us: 60_000,
        command_latency_critical_us: 50_000,
        ..HotnessThresholds::default()
    };
    assert!(!invalid.is_valid());

    let zero_min = HotnessThresholds {
        min_samples: 0,
        ..HotnessThresholds::default()
    };
    assert!(!zero_min.is_valid());
}

#[test]
fn single_sample_spike_does_not_fire_sustained_latency_or_rate() {
    let thresholds = HotnessThresholds::default();
    let window = [
        sample(0, 0, 2, Some(1_000), Some(500)),
        sample(30_000, 500, 2, Some(90_000), Some(40_000)),
        sample(60_000, 1_000, 2, Some(1_500), Some(600)),
    ];
    let report = evaluate(&window, &thresholds);
    assert!(report.is_healthy());
    assert!(!report.has_signal(HotnessSignal::CommandLatency));
    assert!(!report.has_signal(HotnessSignal::JournalLatency));
    assert!(!report.has_signal(HotnessSignal::CommandRate));
    assert!(!report.has_signal(HotnessSignal::QueueGrowth));
}

#[test]
fn sustained_latency_bands_require_all_samples_and_reject_none() {
    let thresholds = HotnessThresholds::default();

    let warn_window = [
        sample(0, 0, 0, Some(10_000), Some(2_000)),
        sample(20_000, 100, 0, Some(55_000), Some(15_000)),
        sample(40_000, 200, 0, Some(12_000), Some(3_000)),
    ];
    let warn_report = evaluate(&warn_window, &thresholds);
    assert_eq!(warn_report.band, HotnessBand::Warning);
    assert_eq!(
        warn_report.band_for(HotnessSignal::CommandLatency),
        Some(HotnessBand::Warning)
    );
    assert_eq!(
        warn_report.band_for(HotnessSignal::JournalLatency),
        Some(HotnessBand::Warning)
    );

    let crit_window = [
        sample(0, 0, 0, Some(50_000), Some(10_000)),
        sample(20_000, 100, 0, Some(60_000), Some(12_000)),
        sample(40_000, 200, 0, Some(70_000), Some(14_000)),
    ];
    let crit_report = evaluate(&crit_window, &thresholds);
    assert_eq!(crit_report.band, HotnessBand::Critical);
    assert!(crit_report.band.is_critical());
    assert_eq!(
        crit_report.band_for(HotnessSignal::CommandLatency),
        Some(HotnessBand::Critical)
    );
    assert_eq!(
        crit_report.band_for(HotnessSignal::JournalLatency),
        Some(HotnessBand::Critical)
    );

    let missing_sample = [
        sample(0, 0, 0, Some(80_000), Some(20_000)),
        sample(20_000, 100, 0, None, None),
        sample(40_000, 200, 0, Some(80_000), Some(20_000)),
    ];
    let missing_report = evaluate(&missing_sample, &thresholds);
    assert!(missing_report.is_healthy());
}

#[test]
fn queue_growth_distinguishes_monotonic_critical_from_warning_and_reversed_clock() {
    let thresholds = HotnessThresholds::default();

    let crit_growth = [
        sample(0, 0, 1, None, None),
        sample(30_000, 0, 6, None, None),
        sample(60_000, 0, 11, None, None),
    ];
    let crit_report = evaluate(&crit_growth, &thresholds);
    assert_eq!(
        crit_report.band_for(HotnessSignal::QueueGrowth),
        Some(HotnessBand::Critical)
    );

    let short_span = [
        sample(0, 0, 1, None, None),
        sample(20_000, 0, 6, None, None),
        sample(59_999, 0, 15, None, None),
    ];
    let short_report = evaluate(&short_span, &thresholds);
    assert_eq!(
        short_report.band_for(HotnessSignal::QueueGrowth),
        Some(HotnessBand::Warning)
    );

    let non_monotonic = [
        sample(0, 0, 1, None, None),
        sample(30_000, 0, 20, None, None),
        sample(60_000, 0, 15, None, None),
    ];
    let non_mono_report = evaluate(&non_monotonic, &thresholds);
    assert_eq!(
        non_mono_report.band_for(HotnessSignal::QueueGrowth),
        Some(HotnessBand::Warning)
    );

    let reversed_clock = [
        sample(90_000, 100, 1, None, None),
        sample(60_000, 200, 10, None, None),
        sample(30_000, 300, 25, None, None),
    ];
    let reversed_report = evaluate(&reversed_clock, &thresholds);
    assert!(reversed_report.is_healthy());
}

#[test]
fn command_rate_exact_integer_boundaries_and_zero_guards() {
    let thresholds = HotnessThresholds {
        command_rate_ceiling_per_minute: 1_000,
        ..HotnessThresholds::default()
    };

    let below_warn = [
        sample(0, 0, 0, None, None),
        sample(30_000, 195, 0, None, None),
        sample(60_000, 399, 0, None, None),
    ];
    assert_eq!(
        evaluate(&below_warn, &thresholds).band_for(HotnessSignal::CommandRate),
        None
    );

    let at_warn = [
        sample(0, 0, 0, None, None),
        sample(30_000, 200, 0, None, None),
        sample(60_000, 400, 0, None, None),
    ];
    assert_eq!(
        evaluate(&at_warn, &thresholds).band_for(HotnessSignal::CommandRate),
        Some(HotnessBand::Warning)
    );

    let at_crit = [
        sample(0, 0, 0, None, None),
        sample(30_000, 350, 0, None, None),
        sample(60_000, 700, 0, None, None),
    ];
    assert_eq!(
        evaluate(&at_crit, &thresholds).band_for(HotnessSignal::CommandRate),
        Some(HotnessBand::Critical)
    );

    let zero_ceiling = HotnessThresholds {
        command_rate_ceiling_per_minute: 0,
        ..thresholds
    };
    assert_eq!(
        evaluate(&at_crit, &zero_ceiling).band_for(HotnessSignal::CommandRate),
        None
    );

    let zero_elapsed = [
        sample(5_000, 0, 0, None, None),
        sample(5_000, 500, 0, None, None),
        sample(5_000, 1_000, 0, None, None),
    ];
    assert_eq!(
        evaluate(&zero_elapsed, &thresholds).band_for(HotnessSignal::CommandRate),
        None
    );
}

#[test]
fn multi_signal_sorts_worst_band_first_and_serde_round_trips() -> Result<(), serde_json::Error> {
    let thresholds = HotnessThresholds::default();
    let mixed = [
        sample(0, 0, 1, Some(15_000), Some(12_000)),
        sample(30_000, 2_500, 3, Some(16_000), Some(13_000)),
        sample(60_000, 4_500, 5, Some(17_000), Some(14_000)),
    ];
    let report = evaluate(&mixed, &thresholds);
    assert_eq!(report.band, HotnessBand::Critical);
    assert!(report.is_hot());
    assert_eq!(report.fired.len(), 4);
    assert_eq!(report.fired[0].band, HotnessBand::Critical);
    assert_eq!(report.fired[1].band, HotnessBand::Critical);
    assert_eq!(report.fired[2].band, HotnessBand::Warning);
    assert_eq!(report.fired[3].band, HotnessBand::Warning);

    assert_eq!(HotnessBand::Healthy.as_str(), "healthy");
    assert_eq!(HotnessBand::Warning.as_str(), "warning");
    assert_eq!(HotnessBand::Critical.as_str(), "critical");

    let json = serde_json::to_string(&report)?;
    assert!(json.contains("\"critical\""));
    assert!(json.contains("\"journal_latency\""));
    assert!(json.contains("\"command_rate\""));
    let decoded: HotnessReport = serde_json::from_str(&json)?;
    assert_eq!(decoded, report);

    let fired_one = FiredSignal {
        signal: HotnessSignal::QueueGrowth,
        band: HotnessBand::Warning,
    };
    let fired_json = serde_json::to_string(&fired_one)?;
    let fired_decoded: FiredSignal = serde_json::from_str(&fired_json)?;
    assert_eq!(fired_decoded, fired_one);
    Ok(())
}
