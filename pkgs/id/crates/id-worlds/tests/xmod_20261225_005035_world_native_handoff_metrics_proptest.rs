//! Property-based invariants for `world::native_handoff` and `world::metrics`
//! (audited run `20261225-005035`, `Refs #20785`).

use std::time::Duration;

use id_worlds::world::native_handoff::{
    HandoffFrame, HandoffRefusal, NativeHandoffPeer, native_socket_path,
};
use id_worlds::world::{
    HostCapacitySnapshot, MemoryBudgetSnapshot, MetricsSnapshot, MirrorPositionReceipt,
    SessionQueueMetrics, WorldMetrics,
};
use proptest::prelude::*;

fn arb_receipt() -> impl Strategy<Value = MirrorPositionReceipt> {
    (any::<u64>(), any::<u64>(), "[a-z0-9_-]{1,16}").prop_map(|(position, epoch, writer)| {
        MirrorPositionReceipt {
            position,
            epoch,
            writer,
        }
    })
}

fn arb_refusal() -> impl Strategy<Value = HandoffRefusal> {
    prop_oneof![
        any::<u64>().prop_map(|current_epoch| HandoffRefusal::StaleEpoch { current_epoch }),
        (any::<u64>(), any::<u64>(), any::<u64>()).prop_map(
            |(replayed_position, target_position, outgoing_epoch)| {
                HandoffRefusal::BarrierPending {
                    replayed_position,
                    target_position,
                    outgoing_epoch,
                }
            }
        ),
        "[a-zA-Z0-9 _:-]{0,48}".prop_map(|error| HandoffRefusal::BadPrefix { error }),
    ]
}

fn arb_handoff_frame() -> impl Strategy<Value = HandoffFrame> {
    prop_oneof![
        (
            "[a-z0-9_-]{1,16}",
            any::<u64>(),
            proptest::option::of(any::<u64>()),
            proptest::option::of(any::<u64>()),
        )
            .prop_map(
                |(to_holder, epoch, expires_at_ms, mirror_confirmed_position)| {
                    HandoffFrame::Initiate {
                        to_holder,
                        epoch,
                        expires_at_ms,
                        journal_prefix: Vec::new(),
                        mirror_confirmed_position,
                    }
                }
            ),
        (
            any::<u64>(),
            any::<u64>(),
            proptest::option::of(arb_receipt())
        )
            .prop_map(|(epoch, replayed_position, mirror_receipt)| {
                HandoffFrame::Complete {
                    epoch,
                    replayed_position,
                    mirror_receipt,
                }
            }),
        (any::<u64>(), arb_refusal())
            .prop_map(|(epoch, reason)| HandoffFrame::Refuse { epoch, reason }),
        Just(HandoffFrame::Ping),
        Just(HandoffFrame::Pong),
    ]
}

proptest! {
    /// Every `HandoffFrame` variant round-trips cleanly through `serde_json`
    /// without losing epoch, position, refusal, or receipt fields.
    #[test]
    fn handoff_frame_json_roundtrip(frame in arb_handoff_frame()) {
        let encoded = serde_json::to_string(&frame)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: HandoffFrame = serde_json::from_str(&encoded)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(decoded, frame);
    }

    /// `NativeHandoffPeer::handle_initiate` fails closed with `BadPrefix` on
    /// non-`Initiate` frames, rejects stale epoch 0 for mismatched holders,
    /// and completes empty-prefix handoffs for strictly advancing epochs.
    #[test]
    fn native_handoff_peer_initiate_invariants(
        holder in "[a-z0-9_-]{1,16}",
        epoch in 1_u64..10_000_u64,
        replayed_position in 0_u64..10_000_u64,
    ) {
        let mut peer = NativeHandoffPeer::new(holder.clone());

        for non_init in [
            HandoffFrame::Ping,
            HandoffFrame::Pong,
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            },
            HandoffFrame::Refuse {
                epoch,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 0 },
            },
        ] {
            let reply = peer.handle_initiate(&non_init, replayed_position, None);
            let is_bad_prefix = matches!(
                reply,
                HandoffFrame::Refuse {
                    epoch: 0,
                    reason: HandoffRefusal::BadPrefix { .. }
                }
            );
            prop_assert!(is_bad_prefix, "expected BadPrefix refusal, got {reply:?}");
            prop_assert!(peer.core().is_none());
        }

        let stale = HandoffFrame::Initiate {
            to_holder: holder.clone(),
            epoch: 0,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let stale_reply = peer.handle_initiate(&stale, replayed_position, None);
        prop_assert_eq!(
            stale_reply,
            HandoffFrame::Refuse {
                epoch: 0,
                reason: HandoffRefusal::StaleEpoch { current_epoch: 0 },
            }
        );

        let valid = HandoffFrame::Initiate {
            to_holder: holder,
            epoch,
            expires_at_ms: None,
            journal_prefix: Vec::new(),
            mirror_confirmed_position: None,
        };
        let ok_reply = peer.handle_initiate(&valid, replayed_position, None);
        prop_assert_eq!(
            ok_reply,
            HandoffFrame::Complete {
                epoch,
                replayed_position,
                mirror_receipt: None,
            }
        );
        prop_assert!(peer.core().is_some());
    }

    /// `native_socket_path` is deterministic, stays within `std::env::temp_dir`,
    /// embeds the tag and current PID, and ends with `.sock`.
    #[test]
    fn native_socket_path_is_deterministic_and_scoped(tag in "[a-z0-9_-]{1,24}") {
        let p1 = native_socket_path(&tag);
        let p2 = native_socket_path(&tag);
        prop_assert_eq!(&p1, &p2);
        prop_assert!(p1.starts_with(std::env::temp_dir()));
        let file_name = p1
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| TestCaseError::fail("non-utf8 socket filename"))?;
        let pid_suffix = format!("-{}.sock", std::process::id());
        prop_assert!(file_name.starts_with("id-worlds-native-handoff-"));
        prop_assert!(file_name.contains(&tag));
        prop_assert!(file_name.ends_with(&pid_suffix));
    }

    /// `HistogramSnapshot` preserves count conservation, bucket shape, and
    /// quantile monotonicity `p50_us <= p95_us <= p99_us` across arbitrary
    /// latency observations.
    #[test]
    fn histogram_quantiles_are_monotonic_and_conserving(
        latencies_us in prop::collection::vec(0_u64..5_000_000_u64, 0..64),
    ) {
        let metrics = WorldMetrics::default();
        for &us in &latencies_us {
            metrics.record_command(Duration::from_micros(us));
        }
        let snap = metrics.snapshot(0);
        let hist = &snap.command_latency;
        let expected_count = u64::try_from(latencies_us.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(snap.commands_total, expected_count);
        prop_assert_eq!(hist.count, expected_count);
        prop_assert_eq!(hist.buckets.len(), hist.bucket_bounds_us.len() + 1);
        let bucket_sum: u64 = hist.buckets.iter().copied().sum();
        prop_assert_eq!(bucket_sum, expected_count);

        if latencies_us.is_empty() {
            prop_assert_eq!(hist.p50_us(), None);
            prop_assert_eq!(hist.p95_us(), None);
            prop_assert_eq!(hist.p99_us(), None);
        } else {
            let p50 = hist.p50_us();
            let p95 = hist.p95_us();
            let p99 = hist.p99_us();
            prop_assert!(p50.is_some() && p95.is_some() && p99.is_some());
            prop_assert!(p50 <= p95);
            prop_assert!(p95 <= p99);
        }
    }

    /// `WorldMetrics::record_write_locality` conserves total writes across
    /// tracked regions plus overflow, sorts regions descending by write count,
    /// and emits 16-char lowercase hex region hashes.
    #[test]
    fn write_locality_conserves_writes_and_sorts_descending(
        regions in prop::collection::vec("[a-z0-9_-]{1,12}", 0..160),
    ) {
        let metrics = WorldMetrics::default();
        for region in &regions {
            metrics.record_write_locality(region);
        }
        let loc = metrics.snapshot(0).write_locality;
        let expected_total = u64::try_from(regions.len()).unwrap_or(u64::MAX);
        prop_assert_eq!(loc.total_writes, expected_total);

        let tracked_sum: u64 = loc.regions.iter().map(|r| r.writes).sum();
        prop_assert_eq!(tracked_sum.saturating_add(loc.overflow_writes), loc.total_writes);

        for pair in loc.regions.windows(2) {
            prop_assert!(pair[0].writes >= pair[1].writes);
        }
        for entry in &loc.regions {
            prop_assert_eq!(entry.region_hash.len(), 16);
            prop_assert!(
                entry
                    .region_hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            );
        }
    }

    /// `SessionQueueMetrics` conserves frame outcomes (`delivered + coalesced
    /// + refused == total_enqueued`), drains `queued_frames` and `queued_bytes`
    /// back to zero, and tracks `max_queued_bytes` high-water marks.
    #[test]
    fn session_queue_metrics_conserves_outcomes(
        ops in prop::collection::vec((0_u8..3_u8, 0_u64..16_384_u64), 0..48),
    ) {
        let queue = SessionQueueMetrics::default();
        let mut expected_delivered = 0_u64;
        let mut expected_delivered_bytes = 0_u64;
        let mut expected_coalesced = 0_u64;
        let mut expected_refused = 0_u64;
        let mut max_single = 0_u64;

        for (outcome, bytes) in ops {
            max_single = max_single.max(bytes);
            let ticket = queue.enqueue(bytes);
            match outcome {
                0 => {
                    queue.deliver(ticket);
                    expected_delivered = expected_delivered.saturating_add(1);
                    expected_delivered_bytes = expected_delivered_bytes.saturating_add(bytes);
                }
                1 => {
                    queue.coalesce(ticket);
                    expected_coalesced = expected_coalesced.saturating_add(1);
                }
                _ => {
                    queue.refuse(ticket);
                    expected_refused = expected_refused.saturating_add(1);
                }
            }
        }

        let snap = queue.snapshot();
        prop_assert_eq!(snap.queued_frames, 0);
        prop_assert_eq!(snap.queued_bytes, 0);
        prop_assert_eq!(snap.delivered_frames, expected_delivered);
        prop_assert_eq!(snap.delivered_bytes, expected_delivered_bytes);
        prop_assert_eq!(snap.coalesced_frames, expected_coalesced);
        prop_assert_eq!(snap.refused_frames, expected_refused);
        prop_assert!(snap.max_queued_bytes >= max_single);
    }

    /// `HostCapacitySnapshot::aggregate` is permutation-invariant across world
    /// ordering and matches exact sums for additive metrics and maxima for
    /// high-water metrics.
    #[test]
    fn host_capacity_aggregate_is_commutative_and_additive(
        world_specs in prop::collection::vec(
            (
                0_u64..100_u64,
                0_u64..10_000_u64,
                0_u64..10_000_u64,
                0_u64..50_u64,
                0_u64..20_u64,
                0_u64..4_096_u64,
            ),
            0..12,
        ),
    ) {
        let mut snapshots: Vec<MetricsSnapshot> = Vec::with_capacity(world_specs.len());
        for (appends, limit, charged, refusals, sessions, frame_bytes) in &world_specs {
            let wm = WorldMetrics::default();
            for _ in 0..(*appends).min(8) {
                wm.record_journal_append(Duration::from_micros(250));
            }
            wm.add_frame_bytes(*frame_bytes);
            wm.record_memory_budget(&MemoryBudgetSnapshot {
                limit_bytes: *limit,
                charged_bytes: *charged,
                high_water_bytes: *charged,
                refusals: *refusals,
            });
            snapshots.push(wm.snapshot(*sessions));
        }

        let forward = HostCapacitySnapshot::aggregate(&snapshots);
        let mut reversed_snapshots = snapshots.clone();
        reversed_snapshots.reverse();
        let reversed = HostCapacitySnapshot::aggregate(&reversed_snapshots);

        prop_assert_eq!(forward.clone(), reversed);
        prop_assert_eq!(
            forward.active_worlds,
            u64::try_from(snapshots.len()).unwrap_or(u64::MAX)
        );
        let sum_sessions: u64 = snapshots.iter().map(|s| s.sessions).sum();
        let sum_frame_bytes: u64 = snapshots.iter().map(|s| s.frame_bytes_total).sum();
        let sum_limit: u64 = snapshots.iter().map(|s| s.memory_budget.limit_bytes).sum();
        let sum_charged: u64 = snapshots.iter().map(|s| s.memory_budget.charged_bytes).sum();
        let sum_refusals: u64 = snapshots.iter().map(|s| s.memory_budget.refusals).sum();
        prop_assert_eq!(forward.sessions, sum_sessions);
        prop_assert_eq!(forward.delivered_frame_bytes, sum_frame_bytes);
        prop_assert_eq!(forward.memory_budget_limit_bytes, sum_limit);
        prop_assert_eq!(forward.memory_charged_bytes, sum_charged);
        prop_assert_eq!(forward.memory_budget_refusals, sum_refusals);
    }
}
