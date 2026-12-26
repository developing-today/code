//! Property-based tests for `world::hotness` and `world_session::session_sends`
//! queue accounting (`SessionQueueMetrics`, `id-worlds` audit wave 47, Refs #20785).

use id_worlds::world::hotness::{
    HotnessBand, HotnessSample, HotnessThresholds, evaluate,
};
use id_worlds::world::SessionQueueMetrics;
use proptest::prelude::*;

proptest! {
    #[test]
    fn hotness_short_window_always_healthy_and_thresholds_validity(
        min_samples in 1usize..12,
        sample_count in 0usize..12,
        cmd_warn in 0u64..100_000,
        cmd_crit in 0u64..100_000,
        j_warn in 0u64..100_000,
        j_crit in 0u64..100_000,
    ) {
        let thresholds = HotnessThresholds {
            command_latency_warning_us: cmd_warn,
            command_latency_critical_us: cmd_crit,
            journal_latency_warning_us: j_warn,
            journal_latency_critical_us: j_crit,
            min_samples,
            ..HotnessThresholds::default()
        };
        prop_assert_eq!(
            thresholds.is_valid(),
            cmd_warn <= cmd_crit && j_warn <= j_crit
        );

        let samples: Vec<HotnessSample> = (0..sample_count)
            .map(|i| HotnessSample {
                at_ms: u64::try_from(i).unwrap_or(0).saturating_mul(1_000),
                commands_total: u64::try_from(i).unwrap_or(0).saturating_mul(10_000),
                queue_depth: u64::try_from(i).unwrap_or(0).saturating_mul(50),
                command_p95_us: Some(u64::MAX / 2),
                journal_p95_us: Some(u64::MAX / 2),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.samples, sample_count);
        if sample_count < min_samples {
            prop_assert_eq!(report.band, HotnessBand::Healthy);
            prop_assert!(report.is_healthy());
            prop_assert!(!report.is_hot());
            prop_assert!(report.fired.is_empty());
        }
    }

    #[test]
    fn hotness_zero_load_window_stays_healthy(
        sample_count in 3usize..16,
        step_ms in 1u64..10_000,
    ) {
        let thresholds = HotnessThresholds::default();
        let samples: Vec<HotnessSample> = (0..sample_count)
            .map(|i| HotnessSample {
                at_ms: u64::try_from(i).unwrap_or(0).saturating_mul(step_ms),
                commands_total: 0,
                queue_depth: 0,
                command_p95_us: Some(0),
                journal_p95_us: Some(0),
            })
            .collect();

        let report = evaluate(&samples, &thresholds);
        prop_assert_eq!(report.band, HotnessBand::Healthy);
        prop_assert!(report.is_healthy());
        prop_assert!(report.fired.is_empty());
    }

    #[test]
    fn session_queue_metrics_conserves_frames_and_bytes_across_deliver_and_refuse(
        ops in prop::collection::vec((1u64..16_384, any::<bool>()), 1..32),
    ) {
        let queue = SessionQueueMetrics::default();
        let mut expected_delivered_frames = 0u64;
        let mut expected_delivered_bytes = 0u64;
        let mut expected_refused_frames = 0u64;

        for (bytes, should_deliver) in ops {
            let ticket = queue.enqueue(bytes);
            let mid = queue.snapshot();
            prop_assert_eq!(mid.queued_frames, 1);
            prop_assert_eq!(mid.queued_bytes, bytes);
            prop_assert!(mid.max_queued_bytes >= bytes);

            if should_deliver {
                queue.deliver(ticket);
                expected_delivered_frames += 1;
                expected_delivered_bytes += bytes;
            } else {
                queue.refuse(ticket);
                expected_refused_frames += 1;
            }
        }

        let end = queue.snapshot();
        prop_assert_eq!(end.queued_frames, 0);
        prop_assert_eq!(end.queued_bytes, 0);
        prop_assert_eq!(end.delivered_frames, expected_delivered_frames);
        prop_assert_eq!(end.delivered_bytes, expected_delivered_bytes);
        prop_assert_eq!(end.refused_frames, expected_refused_frames);
    }
}
