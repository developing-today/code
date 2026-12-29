//! Property-based tests for `world::journal` serialization contracts and
//! `world::metrics` latency/queue accounting invariants (Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::time::Duration;

use id_worlds::world::{
    CoordinatorJournalEntry, HistogramSnapshot, JOURNAL_VERSION, JOURNAL_VERSION_ADMISSION_LOCKS,
    JOURNAL_VERSION_WRITE_LEASE, MAX_JOURNAL_VERSION, SessionQueueMetrics, TrustBasis,
    TrustDecision, WorldMetrics,
};
use proptest::prelude::*;

fn arb_trust_basis() -> impl Strategy<Value = TrustBasis> {
    prop_oneof![
        Just(TrustBasis::SignatureVerified),
        Just(TrustBasis::NoTrustList),
        Just(TrustBasis::ServerCompiled),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn coordinator_journal_entry_and_trust_decision_json_roundtrip(
        handoff_id in "[0-9a-f]{32}",
        entity_ref in "[a-z0-9_:-]{1,32}",
        source_region in "[a-z0-9-]{2,16}",
        target_region in "[a-z0-9-]{2,16}",
        dest_jurisdiction in prop::option::of("[A-Z]{2}"),
        epoch in any::<u64>(),
        map_epoch in any::<u64>(),
        ts in any::<u64>(),
        digest in "[0-9a-f]{64}",
        reason in "[a-zA-Z0-9 _-]{1,40}",
        basis in arb_trust_basis(),
        publisher in prop::option::of("[0-9a-f]{64}"),
    ) {
        prop_assert!(JOURNAL_VERSION <= MAX_JOURNAL_VERSION);
        prop_assert!(JOURNAL_VERSION_WRITE_LEASE <= MAX_JOURNAL_VERSION);
        prop_assert!(JOURNAL_VERSION_ADMISSION_LOCKS <= MAX_JOURNAL_VERSION);

        let entries = vec![
            CoordinatorJournalEntry::HandoffStarted {
                handoff_id: handoff_id.clone(),
                entity_ref: entity_ref.clone(),
                source_region: source_region.clone(),
                target_region: target_region.clone(),
                destination_jurisdiction: dest_jurisdiction,
                expected_owner_epoch: epoch,
                region_map_epoch: map_epoch,
                program_module_hash: digest.clone(),
                payload_schema: "v1".to_owned(),
                requested_at: ts,
            },
            CoordinatorJournalEntry::HandoffExportDispatched {
                handoff_id: handoff_id.clone(),
            },
            CoordinatorJournalEntry::HandoffExportObserved {
                handoff_id: handoff_id.clone(),
                payload_digest: digest.clone(),
                observed_at: ts,
            },
            CoordinatorJournalEntry::HandoffImportObserved {
                handoff_id: handoff_id.clone(),
                payload_digest: digest.clone(),
                observed_at: ts,
            },
            CoordinatorJournalEntry::HandoffCompleted {
                handoff_id: handoff_id.clone(),
                entity_ref: entity_ref.clone(),
                source_region,
                target_region,
                payload_digest: digest.clone(),
                new_owner_epoch: epoch.saturating_add(1),
                new_region_map_epoch: map_epoch.saturating_add(1),
                program_module_hash: digest,
                payload_schema: "v1".to_owned(),
            },
            CoordinatorJournalEntry::HandoffCancelled {
                handoff_id,
                entity_ref,
                reason,
            },
        ];

        for entry in entries {
            let encoded = serde_json::to_string(&entry).unwrap();
            let decoded: CoordinatorJournalEntry = serde_json::from_str(&encoded).unwrap();
            prop_assert_eq!(decoded, entry);
        }

        let decision = TrustDecision { basis, publisher };
        let dec_json = serde_json::to_string(&decision).unwrap();
        let dec_back: TrustDecision = serde_json::from_str(&dec_json).unwrap();
        prop_assert_eq!(dec_back, decision);
    }

    #[test]
    fn world_metrics_command_refused_and_histogram_quantile_ordering(
        latencies_us in prop::collection::vec(0u64..15_000_000, 1..40),
        refusals in 0usize..20,
        sessions in 0u64..100,
    ) {
        let empty = HistogramSnapshot::default();
        prop_assert_eq!(empty.p50_us(), None);
        prop_assert_eq!(empty.p95_us(), None);
        prop_assert_eq!(empty.p99_us(), None);

        let metrics = WorldMetrics::default();
        for &us in &latencies_us {
            metrics.record_command(Duration::from_micros(us));
        }
        for _ in 0..refusals {
            metrics.record_refused_command();
        }

        let snap = metrics.snapshot(sessions);
        prop_assert_eq!(snap.commands_total, latencies_us.len() as u64);
        prop_assert_eq!(snap.commands_refused_total, refusals as u64);
        prop_assert_eq!(snap.command_latency.count, latencies_us.len() as u64);
        let expected_sum: u64 = latencies_us.iter().copied().sum();
        prop_assert_eq!(snap.command_latency.sum_us, expected_sum);

        let p50 = snap.command_latency.p50_us().unwrap();
        let p95 = snap.command_latency.p95_us().unwrap();
        let p99 = snap.command_latency.p99_us().unwrap();
        prop_assert!(p50 <= p95);
        prop_assert!(p95 <= p99);
    }

    #[test]
    fn session_queue_metrics_enqueue_deliver_and_drop_accounting(
        sizes in prop::collection::vec(1u64..4096, 1..24),
        deliver_mask in prop::collection::vec(any::<bool>(), 24),
    ) {
        let queue = SessionQueueMetrics::default();
        let mut tickets = Vec::with_capacity(sizes.len());
        let mut running_bytes = 0u64;
        let mut expected_peak = 0u64;

        for &sz in &sizes {
            tickets.push(queue.enqueue(sz));
            running_bytes = running_bytes.saturating_add(sz);
            expected_peak = expected_peak.max(running_bytes);
        }

        let mid = queue.snapshot();
        prop_assert_eq!(mid.queued_frames, sizes.len() as u64);
        prop_assert_eq!(mid.queued_bytes, running_bytes);
        prop_assert!(mid.max_queued_bytes >= expected_peak);

        // A ticket now leaves the queue only through an explicit terminal
        // outcome; production's session layer refuses a ticket whose send
        // never completes (see `PendingSend`'s Drop in session_sends.rs),
        // so the non-delivered arm is modelled with `refuse`, not `drop`.
        let mut delivered = 0u64;
        let mut refused = 0u64;
        for (ticket, should_deliver) in tickets.into_iter().zip(deliver_mask.into_iter()) {
            if should_deliver {
                queue.deliver(ticket);
                delivered += 1;
            } else {
                queue.refuse(ticket);
                refused += 1;
            }
        }

        let end = queue.snapshot();
        prop_assert_eq!(end.queued_frames, 0);
        prop_assert_eq!(end.queued_bytes, 0);
        prop_assert_eq!(end.delivered_frames, delivered);
        prop_assert_eq!(end.refused_frames, refused);
        prop_assert!(end.max_queued_bytes >= expected_peak);
    }
}
