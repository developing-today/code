//! Sustained hotness evaluation over metrics snapshots (#2275, the
//! consumer half of the #2059 hot-world investigation, doc §2).
//!
//! The investigation's trigger discipline: act only on **sustained**
//! signals (windows of 3+ snapshots), never on a spike — worlds are
//! bursty by nature. Every rule here therefore looks at the whole
//! sample window: latency bands must hold in *every* sample, queue
//! growth must persist across the window, and the command rate is a
//! window average. One hot sample among healthy ones fires nothing.
//!
//! The queue signal samples the `actor_queue_depth` gauge trend, per
//! the #2275 refinement (comment 6532029493): `actor_queue_depth_max`
//! is a lifetime high-water mark (`fetch_max`, never reset), so it can
//! prove a burst happened but can never show growth or recovery inside
//! a window — it is deliberately never read here.

use serde::{Deserialize, Serialize};

use super::metrics::MetricsSnapshot;

/// How hot a world is, from the §2 bands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotnessBand {
    /// No sustained signal in the window.
    #[default]
    Healthy,
    /// A signal held in its warning band for the whole window.
    Warning,
    /// A signal held in its critical band for the whole window.
    Critical,
}

impl HotnessBand {
    /// Whether no sustained hotness signal fired.
    #[must_use]
    pub const fn is_healthy(self) -> bool {
        matches!(self, Self::Healthy)
    }

    /// Whether a sustained warning or critical signal fired.
    #[must_use]
    pub const fn is_hot(self) -> bool {
        !self.is_healthy()
    }

    /// Whether a sustained critical signal fired.
    #[must_use]
    pub const fn is_critical(self) -> bool {
        matches!(self, Self::Critical)
    }

    /// Canonical snake-case label matching the serialized representation.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }
}

/// Which §2 signal fired.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotnessSignal {
    /// Sustained command rate vs the ceiling.
    CommandRate,
    /// Sampled actor queue depth growing across the window.
    QueueGrowth,
    /// Sustained command-latency p95.
    CommandLatency,
    /// Sustained journal-append-latency p95.
    JournalLatency,
}

/// One signal that fired, and the band it reached.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiredSignal {
    /// The signal that fired.
    pub signal: HotnessSignal,
    /// The band it reached.
    pub band: HotnessBand,
}

/// The outcome of evaluating one window of samples.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotnessReport {
    /// The worst band any signal reached.
    pub band: HotnessBand,
    /// Every signal that fired, worst first.
    pub fired: Vec<FiredSignal>,
    /// Samples in the evaluated window.
    pub samples: usize,
}

impl HotnessReport {
    /// Whether the evaluated window is healthy.
    #[must_use]
    pub const fn is_healthy(&self) -> bool {
        self.band.is_healthy()
    }

    /// Whether any sustained warning or critical signal fired.
    #[must_use]
    pub const fn is_hot(&self) -> bool {
        self.band.is_hot()
    }

    /// Whether `signal` fired in this report.
    #[must_use]
    pub fn has_signal(&self, signal: HotnessSignal) -> bool {
        self.fired.iter().any(|fired| fired.signal == signal)
    }

    /// Band reached by `signal`, if it fired in this report.
    #[must_use]
    pub fn band_for(&self, signal: HotnessSignal) -> Option<HotnessBand> {
        self.fired
            .iter()
            .find(|fired| fired.signal == signal)
            .map(|fired| fired.band)
    }
}

/// One snapshot reduced to the fields the evaluator reads, stamped with
/// the time it was taken (the rate rule needs real time between the
/// window's first and last samples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotnessSample {
    /// When the snapshot was taken, unix milliseconds.
    pub at_ms: u64,
    /// `commands_total` at snapshot time.
    pub commands_total: u64,
    /// Sampled `actor_queue_depth` (the gauge, never the max).
    pub queue_depth: u64,
    /// Command-latency p95, when any command was observed.
    pub command_p95_us: Option<u64>,
    /// Journal-append-latency p95, when any append was observed.
    pub journal_p95_us: Option<u64>,
}

impl HotnessSample {
    /// Reduce a snapshot to a sample taken at `at_ms`.
    #[must_use]
    pub fn from_snapshot(at_ms: u64, snapshot: &MetricsSnapshot) -> Self {
        Self {
            at_ms,
            commands_total: snapshot.commands_total,
            queue_depth: snapshot.actor_queue_depth,
            command_p95_us: snapshot.command_latency.p95_us(),
            journal_p95_us: snapshot.journal_append_latency.p95_us(),
        }
    }
}

/// Band thresholds, from the #2059 investigation §2. The command-rate
/// ceiling is the one number the investigation leaves to the operator
/// (it is the actor's saturation rate for the deployment), so it is a
/// field with a documented default, not a constant buried in the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotnessThresholds {
    /// Command-rate ceiling, commands per minute (the §2 "soft cap").
    pub command_rate_ceiling_per_minute: u64,
    /// Command-latency p95 warning bound, microseconds (§2: 10 ms).
    pub command_latency_warning_us: u64,
    /// Command-latency p95 critical bound, microseconds (§2: 50 ms).
    pub command_latency_critical_us: u64,
    /// Journal-latency p95 warning bound, microseconds (§2: 2 ms).
    pub journal_latency_warning_us: u64,
    /// Journal-latency p95 critical bound, microseconds (§2: 10 ms).
    pub journal_latency_critical_us: u64,
    /// Minimum queue-depth increase for a critical growth signal.
    pub queue_growth_critical_min_delta: u64,
    /// Minimum elapsed time across the window for critical queue growth.
    pub queue_growth_critical_min_span_ms: u64,
    /// Minimum samples before any rule may fire (§2: 3+ snapshots).
    pub min_samples: usize,
}

impl Default for HotnessThresholds {
    fn default() -> Self {
        Self {
            command_rate_ceiling_per_minute: 6_000,
            command_latency_warning_us: 10_000,
            command_latency_critical_us: 50_000,
            journal_latency_warning_us: 2_000,
            journal_latency_critical_us: 10_000,
            queue_growth_critical_min_delta: 10,
            queue_growth_critical_min_span_ms: 60_000,
            min_samples: 3,
        }
    }
}

impl HotnessThresholds {
    /// Whether threshold ordering and minimum sample count are self-consistent.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.min_samples >= 1
            && self.command_latency_warning_us <= self.command_latency_critical_us
            && self.journal_latency_warning_us <= self.journal_latency_critical_us
    }
}

/// Evaluate one window of samples (oldest first) against the §2 bands.
///
/// Scans the window in a single pass for queue growth and both latency
/// bands, and guards against vacuous `Critical` alerts when `samples` is
/// empty or has fewer than two points for trend evaluation.
#[must_use]
pub fn evaluate(samples: &[HotnessSample], thresholds: &HotnessThresholds) -> HotnessReport {
    if samples.is_empty() || samples.len() < thresholds.min_samples {
        return HotnessReport {
            band: HotnessBand::Healthy,
            fired: Vec::new(),
            samples: samples.len(),
        };
    }

    let mut monotonic_queue = samples.len() >= 2;
    let mut cmd_all_warn = true;
    let mut cmd_all_crit = true;
    let mut journal_all_warn = true;
    let mut journal_all_crit = true;
    let mut prev_queue: Option<u64> = None;

    for sample in samples {
        if let Some(prev) = prev_queue {
            monotonic_queue &= sample.queue_depth > prev;
        }
        prev_queue = Some(sample.queue_depth);

        match sample.command_p95_us {
            Some(p95) => {
                cmd_all_warn &= p95 >= thresholds.command_latency_warning_us;
                cmd_all_crit &= p95 >= thresholds.command_latency_critical_us;
            }
            None => {
                cmd_all_warn = false;
                cmd_all_crit = false;
            }
        }

        match sample.journal_p95_us {
            Some(p95) => {
                journal_all_warn &= p95 >= thresholds.journal_latency_warning_us;
                journal_all_crit &= p95 >= thresholds.journal_latency_critical_us;
            }
            None => {
                journal_all_warn = false;
                journal_all_crit = false;
            }
        }
    }

    let mut fired: Vec<FiredSignal> = Vec::with_capacity(4);
    let queue_band = if samples.len() >= 2 {
        samples
            .first()
            .zip(samples.last())
            .and_then(|(first, last)| {
                let elapsed_ms = last.at_ms.checked_sub(first.at_ms)?;
                if monotonic_queue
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
            })
    } else {
        None
    };
    if let Some(band) = queue_band {
        fired.push(FiredSignal {
            signal: HotnessSignal::QueueGrowth,
            band,
        });
    }
    if let Some(band) = latency_band_from_flags(cmd_all_warn, cmd_all_crit) {
        fired.push(FiredSignal {
            signal: HotnessSignal::CommandLatency,
            band,
        });
    }
    if let Some(band) = latency_band_from_flags(journal_all_warn, journal_all_crit) {
        fired.push(FiredSignal {
            signal: HotnessSignal::JournalLatency,
            band,
        });
    }
    if let Some(band) = command_rate_band(samples, thresholds) {
        fired.push(FiredSignal {
            signal: HotnessSignal::CommandRate,
            band,
        });
    }
    if fired.len() > 1 {
        fired.sort_by_key(|fired| std::cmp::Reverse(fired.band));
    }
    HotnessReport {
        band: fired
            .first()
            .map_or(HotnessBand::Healthy, |fired| fired.band),
        fired,
        samples: samples.len(),
    }
}

const fn latency_band_from_flags(all_warning: bool, all_critical: bool) -> Option<HotnessBand> {
    if all_critical {
        Some(HotnessBand::Critical)
    } else if all_warning {
        Some(HotnessBand::Warning)
    } else {
        None
    }
}

/// Sustained command rate vs ceiling (§2): the window's average rate —
/// ≥ 70% of ceiling is critical, ≥ 40% is a warning.
fn command_rate_band(
    samples: &[HotnessSample],
    thresholds: &HotnessThresholds,
) -> Option<HotnessBand> {
    let first = samples.first()?;
    let last = samples.last()?;
    let elapsed_ms = last.at_ms.checked_sub(first.at_ms)?;
    if elapsed_ms == 0 || thresholds.command_rate_ceiling_per_minute == 0 {
        return None;
    }
    let commands = last.commands_total.saturating_sub(first.commands_total);
    // Commands per minute, scaled by 100 so the band comparison stays
    // in integers: rate_pct = commands * 60_000 * 100 / (elapsed * ceiling).
    let numerator = u128::from(commands)
        .saturating_mul(60_000)
        .saturating_mul(100);
    let denominator = u128::from(elapsed_ms)
        .saturating_mul(u128::from(thresholds.command_rate_ceiling_per_minute));
    if denominator == 0 {
        return None;
    }
    let rate_pct = numerator / denominator;
    if rate_pct >= 70 {
        Some(HotnessBand::Critical)
    } else if rate_pct >= 40 {
        Some(HotnessBand::Warning)
    } else {
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    fn sample(
        at_ms: u64,
        commands: u64,
        queue: u64,
        command_p95: Option<u64>,
        journal_p95: Option<u64>,
    ) -> HotnessSample {
        HotnessSample {
            at_ms,
            commands_total: commands,
            queue_depth: queue,
            command_p95_us: command_p95,
            journal_p95_us: journal_p95,
        }
    }

    #[test]
    fn sustained_critical_latency_triggers() {
        // Command p95 at 60 ms (> the 50 ms critical bound) in every
        // sample of the window: sustained critical.
        let samples: Vec<_> = (0..3)
            .map(|i| sample(i * 60_000, 100, 0, Some(60_000), Some(100)))
            .collect();
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Critical);
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::CommandLatency,
            band: HotnessBand::Critical,
        }));
    }

    #[test]
    fn a_spike_does_not_trigger() {
        // One 60 ms sample among healthy ones: the latency rule needs
        // the band in *every* sample, so nothing fires.
        let samples = vec![
            sample(0, 100, 0, Some(60_000), Some(100)),
            sample(60_000, 200, 0, Some(1_000), Some(100)),
            sample(120_000, 300, 0, Some(1_000), Some(100)),
        ];
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Healthy);
        assert_eq!(report.fired, [] as [FiredSignal; 0]);
    }

    #[test]
    fn queue_growth_is_detected_from_the_gauge_trend() {
        // Meaningful monotonic growth sustained for a minute is critical.
        let samples: Vec<_> = (0..4)
            .map(|i| sample(i * 20_000, 100, i * 10, Some(100), Some(100)))
            .collect();
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Critical);
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::QueueGrowth,
            band: HotnessBand::Critical,
        }));

        // Tiny request-driven increases across three immediate snapshots
        // do not manufacture a critical signal.
        let samples = vec![
            sample(10, 100, 0, Some(100), Some(100)),
            sample(11, 100, 1, Some(100), Some(100)),
            sample(12, 100, 2, Some(100), Some(100)),
        ];
        assert_ne!(
            evaluate(&samples, &HotnessThresholds::default()).band,
            HotnessBand::Critical
        );

        // Net growth without monotonic growth is a warning.
        let samples = vec![
            sample(0, 100, 1, Some(100), Some(100)),
            sample(60_000, 200, 5, Some(100), Some(100)),
            sample(120_000, 300, 3, Some(100), Some(100)),
        ];
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Warning);
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::QueueGrowth,
            band: HotnessBand::Warning,
        }));
    }

    #[test]
    fn sustained_command_rate_triggers() {
        // 800 commands/minute against a 1000/minute ceiling = 80%.
        let thresholds = HotnessThresholds {
            command_rate_ceiling_per_minute: 1_000,
            ..HotnessThresholds::default()
        };
        let samples = vec![
            sample(0, 0, 0, Some(100), Some(100)),
            sample(300_000, 4_000, 0, Some(100), Some(100)),
            sample(600_000, 8_000, 0, Some(100), Some(100)),
        ];
        let report = evaluate(&samples, &thresholds);
        assert_eq!(report.band, HotnessBand::Critical);
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::CommandRate,
            band: HotnessBand::Critical,
        }));
    }

    #[test]
    fn too_few_samples_never_fire() {
        let samples = vec![
            sample(0, 0, 1, Some(60_000), Some(60_000)),
            sample(60_000, 100, 9, Some(60_000), Some(60_000)),
        ];
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Healthy);
        assert_eq!(report.fired, [] as [FiredSignal; 0]);
        assert_eq!(report.samples, 2);
    }

    #[test]
    fn degenerate_min_samples_zero_or_one_never_vacuously_fires_critical() {
        let zero_min = HotnessThresholds {
            min_samples: 0,
            ..HotnessThresholds::default()
        };
        let empty = evaluate(&[], &zero_min);
        assert_eq!(empty.band, HotnessBand::Healthy);
        assert!(empty.fired.is_empty());

        let one_min = HotnessThresholds {
            min_samples: 1,
            ..HotnessThresholds::default()
        };
        let single = evaluate(&[sample(0, 10, 0, Some(100), Some(100))], &one_min);
        assert_eq!(single.band, HotnessBand::Healthy);
        assert!(single.fired.is_empty());
    }

    #[test]
    fn mixed_warning_and_critical_signals_sort_worst_first_in_single_pass() {
        let samples = vec![
            sample(0, 100, 1, Some(12_000), Some(15_000)),
            sample(60_000, 200, 5, Some(15_000), Some(12_000)),
            sample(120_000, 300, 3, Some(20_000), Some(11_000)),
        ];
        let report = evaluate(&samples, &HotnessThresholds::default());
        assert_eq!(report.band, HotnessBand::Critical);
        assert_eq!(
            report.fired.first().map(|s| s.signal),
            Some(HotnessSignal::JournalLatency)
        );
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::CommandLatency,
            band: HotnessBand::Warning,
        }));
        assert!(report.fired.contains(&FiredSignal {
            signal: HotnessSignal::QueueGrowth,
            band: HotnessBand::Warning,
        }));
    }

    #[test]
    fn band_report_and_threshold_introspection_helpers() {
        let defaults = HotnessThresholds::default();
        assert!(defaults.is_valid());
        let inverted = HotnessThresholds {
            command_latency_warning_us: 60_000,
            command_latency_critical_us: 50_000,
            ..defaults.clone()
        };
        assert!(!inverted.is_valid());
        let zero_min = HotnessThresholds {
            min_samples: 0,
            ..defaults.clone()
        };
        assert!(!zero_min.is_valid());

        let healthy = evaluate(
            &[
                sample(0, 100, 0, Some(100), Some(100)),
                sample(60_000, 110, 0, Some(100), Some(100)),
                sample(120_000, 120, 0, Some(100), Some(100)),
            ],
            &defaults,
        );
        assert!(healthy.is_healthy());
        assert!(!healthy.is_hot());
        assert!(!healthy.band.is_critical());
        assert_eq!(healthy.band.as_str(), "healthy");
        assert!(!healthy.has_signal(HotnessSignal::CommandLatency));
        assert_eq!(healthy.band_for(HotnessSignal::CommandLatency), None);

        let mixed = evaluate(
            &[
                sample(0, 100, 1, Some(12_000), Some(15_000)),
                sample(60_000, 200, 5, Some(15_000), Some(12_000)),
                sample(120_000, 300, 3, Some(20_000), Some(11_000)),
            ],
            &defaults,
        );
        assert!(mixed.is_hot());
        assert!(mixed.band.is_critical());
        assert_eq!(mixed.band.as_str(), "critical");
        assert!(mixed.has_signal(HotnessSignal::JournalLatency));
        assert_eq!(
            mixed.band_for(HotnessSignal::JournalLatency),
            Some(HotnessBand::Critical)
        );
        assert_eq!(
            mixed.band_for(HotnessSignal::CommandLatency),
            Some(HotnessBand::Warning)
        );
        assert_eq!(mixed.band_for(HotnessSignal::CommandRate), None);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptest_invariants {
    use proptest::prelude::*;

    use super::*;

    fn sample_strategy() -> impl Strategy<Value = HotnessSample> {
        (
            0u64..=10_000_000u64,
            0u64..=1_000_000u64,
            0u64..=1_000u64,
            prop::option::of(0u64..=200_000u64),
            prop::option::of(0u64..=200_000u64),
        )
            .prop_map(
                |(at_ms, commands_total, queue_depth, command_p95_us, journal_p95_us)| {
                    HotnessSample {
                        at_ms,
                        commands_total,
                        queue_depth,
                        command_p95_us,
                        journal_p95_us,
                    }
                },
            )
    }

    proptest! {
        #[test]
        fn report_band_equals_max_fired_band_and_is_sorted_worst_first(
            samples in prop::collection::vec(sample_strategy(), 0..=10),
            min_samples in 0usize..=5usize,
            ceiling in 0u64..=20_000u64,
        ) {
            let thresholds = HotnessThresholds {
                min_samples,
                command_rate_ceiling_per_minute: ceiling,
                ..HotnessThresholds::default()
            };
            let report = evaluate(&samples, &thresholds);
            prop_assert_eq!(report.samples, samples.len());
            prop_assert!(
                report
                    .fired
                    .windows(2)
                    .all(|pair| pair[0].band >= pair[1].band)
            );
            let expected_band = report
                .fired
                .first()
                .map_or(HotnessBand::Healthy, |sig| sig.band);
            prop_assert_eq!(report.band, expected_band);

            if samples.is_empty() || samples.len() < min_samples {
                prop_assert_eq!(report.band, HotnessBand::Healthy);
                prop_assert!(report.fired.is_empty());
            }

            let json = serde_json::to_string(&report).unwrap();
            let decoded: HotnessReport = serde_json::from_str(&json).unwrap();
            prop_assert_eq!(decoded, report);
        }

        #[test]
        fn single_healthy_sample_suppresses_latency_signals(
            mut samples in prop::collection::vec(sample_strategy(), 3..=8),
            healthy_idx in 0usize..8usize,
        ) {
            let thresholds = HotnessThresholds::default();
            let idx = healthy_idx % samples.len();
            samples[idx].command_p95_us = Some(thresholds.command_latency_warning_us.saturating_sub(1));
            samples[idx].journal_p95_us = None;
            let report = evaluate(&samples, &thresholds);
            prop_assert!(
                !report
                    .fired
                    .iter()
                    .any(|s| s.signal == HotnessSignal::CommandLatency)
            );
            prop_assert!(
                !report
                    .fired
                    .iter()
                    .any(|s| s.signal == HotnessSignal::JournalLatency)
            );
        }

        #[test]
        fn command_rate_suppressed_when_elapsed_non_positive_or_ceiling_zero(
            mut samples in prop::collection::vec(sample_strategy(), 3..=6),
            base_at in 1000u64..=50_000u64,
            zero_ceiling in any::<bool>(),
        ) {
            let thresholds = HotnessThresholds {
                command_rate_ceiling_per_minute: if zero_ceiling { 0 } else { 1_000 },
                ..HotnessThresholds::default()
            };
            if !zero_ceiling {
                if let Some(first) = samples.first_mut() {
                    first.at_ms = base_at;
                }
                if let Some(last) = samples.last_mut() {
                    last.at_ms = base_at;
                }
            }
            let report = evaluate(&samples, &thresholds);
            prop_assert!(
                !report
                    .fired
                    .iter()
                    .any(|s| s.signal == HotnessSignal::CommandRate)
            );
        }
    }
}
