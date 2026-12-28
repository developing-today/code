#![allow(missing_docs)]

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessSignal, HotnessThresholds, evaluate,
};
use id_worlds::world::{Clock, ManualClock, hex_encode};
use proptest::prelude::*;

proptest! {
    #[test]
    fn manual_clock_advances_monotonically_and_matches_instant_delta(
        epoch_ms in 0u64..1_000_000_000_000u64,
        steps in prop::collection::vec(0u32..100_000u32, 0..16),
    ) {
        let clock = ManualClock::new(epoch_ms);
        let t0 = clock.now_instant();
        let mut expected_offset = 0u64;

        for step in steps {
            clock.advance(u64::from(step));
            expected_offset = expected_offset.saturating_add(u64::from(step));
            prop_assert_eq!(clock.now_ms(), epoch_ms.saturating_add(expected_offset));
            prop_assert_eq!(
                clock.now_instant().duration_since(t0).as_millis(),
                u128::from(expected_offset)
            );
        }
    }

    #[test]
    fn hex_encode_produces_exact_lowercase_hex(bytes in prop::collection::vec(any::<u8>(), 0..128)) {
        let encoded = hex_encode(&bytes);
        prop_assert_eq!(encoded.len(), bytes.len() * 2);
        prop_assert!(encoded
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        for (i, &byte) in bytes.iter().enumerate() {
            let expected = format!("{byte:02x}");
            prop_assert_eq!(&encoded[i * 2..i * 2 + 2], expected.as_str());
        }
    }

    #[test]
    fn hotness_band_ordering_predicates_and_json_roundtrip(
        idx in 0usize..3usize,
    ) {
        let bands = [HotnessBand::Healthy, HotnessBand::Warning, HotnessBand::Critical];
        let band = bands[idx];
        prop_assert!(HotnessBand::Healthy < HotnessBand::Warning);
        prop_assert!(HotnessBand::Warning < HotnessBand::Critical);
        prop_assert_eq!(HotnessBand::default(), HotnessBand::Healthy);

        prop_assert_eq!(band.is_healthy(), band == HotnessBand::Healthy);
        prop_assert_eq!(band.is_hot(), band != HotnessBand::Healthy);
        prop_assert_eq!(band.is_critical(), band == HotnessBand::Critical);

        let json_res = serde_json::to_string(&band);
        prop_assert!(json_res.is_ok());
        if let Ok(json) = json_res {
            let expected_json = format!("\"{}\"", band.as_str());
            prop_assert_eq!(json.as_str(), expected_json.as_str());
            let decoded: Result<HotnessBand, _> = serde_json::from_str(&json);
            prop_assert_eq!(decoded.ok(), Some(band));
        }
    }

    #[test]
    fn hotness_evaluate_is_healthy_below_min_samples(
        min_samples in 2usize..=6usize,
        count in 0usize..6usize,
        queue_depth in 0u64..1_000u64,
    ) {
        prop_assume!(count < min_samples);
        let thresholds = HotnessThresholds {
            min_samples,
            ..HotnessThresholds::default()
        };
        prop_assert!(thresholds.is_valid());

        let samples: Vec<HotnessSample> = (0..count)
            .map(|i| HotnessSample {
                at_ms: (i as u64) * 60_000,
                commands_total: (i as u64) * 100_000,
                queue_depth: queue_depth.saturating_add((i as u64) * 100),
                command_p95_us: Some(500_000),
                journal_p95_us: Some(500_000),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert!(report.is_healthy());
        prop_assert!(!report.is_hot());
        prop_assert!(report.fired.is_empty());
        prop_assert_eq!(report.samples, count);
    }

    #[test]
    fn hotness_evaluate_never_fires_latency_on_single_spike(
        n in 3usize..=8usize,
        spike_idx in 0usize..8usize,
        spike_p95 in 50_000u64..500_000u64,
    ) {
        let spike_idx = spike_idx % n;
        let thresholds = HotnessThresholds::default();
        let samples: Vec<HotnessSample> = (0..n)
            .map(|i| HotnessSample {
                at_ms: (i as u64) * 10_000,
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: Some(if i == spike_idx { spike_p95 } else { 1_000 }),
                journal_p95_us: Some(if i == spike_idx { spike_p95 } else { 500 }),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert!(!report.has_signal(HotnessSignal::CommandLatency));
        prop_assert!(!report.has_signal(HotnessSignal::JournalLatency));
        prop_assert!(report.is_healthy());
    }

    #[test]
    fn hotness_evaluate_fires_sustained_critical_latency_and_sorted_worst_first(
        n in 3usize..=6usize,
        cmd_excess in 0u64..50_000u64,
        journal_excess in 0u64..5_000u64,
    ) {
        let thresholds = HotnessThresholds::default();
        let cmd_p95 = thresholds.command_latency_critical_us.saturating_add(cmd_excess);
        let journal_p95 = thresholds.journal_latency_warning_us.saturating_add(
            journal_excess % (thresholds.journal_latency_critical_us - thresholds.journal_latency_warning_us),
        );
        let samples: Vec<HotnessSample> = (0..n)
            .map(|i| HotnessSample {
                at_ms: (i as u64) * 10_000,
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: Some(cmd_p95),
                journal_p95_us: Some(journal_p95),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.band, HotnessBand::Critical);
        prop_assert_eq!(report.band_for(HotnessSignal::CommandLatency), Some(HotnessBand::Critical));
        prop_assert_eq!(report.band_for(HotnessSignal::JournalLatency), Some(HotnessBand::Warning));
        for pair in report.fired.windows(2) {
            prop_assert!(pair[0].band >= pair[1].band);
        }
    }
}
