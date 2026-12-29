#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based tests covering `graph_frontier`,
//! `snapshot_serving`, and `thin_codec` (Run 20261224-101139).
//!
//! Refs #4406, #20785.

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::relay_gate::MembershipFrontier;
use id_sync::serving_limits::{OwnerAggregateLimits, ServingRefusal, ShareServingLimits};
use id_sync::snapshot_serving::{SnapshotReadContext, SnapshotServing};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame,
    encode_thin_frame,
};
use proptest::prelude::*;
use tempfile::tempdir;

fn arb_qos_non_bulk() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `GraphFrontier` fails closed on arbitrary malformed or unknown origin
    /// keys and group hashes without panicking.
    #[test]
    fn prop_graph_frontier_fails_closed_on_unknown_and_malformed_inputs(
        origin in "[0-9a-zA-Z _:-]{0,72}",
        group in "[0-9a-zA-Z _:-]{0,72}",
    ) {
        let dir = tempdir().unwrap();
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0).unwrap();
        let frontier = GraphFrontier::new(SharedEventStore::new(store));
        prop_assert!(!frontier.is_authorized(&origin, &group));
        prop_assert!(format!("{frontier:?}").contains("GraphFrontier"), "expected match");
    }

    /// `SnapshotServing::serve_page` partitions a snapshot into exact,
    /// non-overlapping resumable pages, returns empty for out-of-range `from`,
    /// and enforces owner concurrency ceilings loudly.
    #[test]
    fn prop_snapshot_serving_resumable_partition_and_concurrency_cap(
        item_lens in prop::collection::vec(1_usize..40_usize, 1..16),
        max_objects in 1_u64..5_u64,
        now_ms in 1_000_u64..100_000_u64,
    ) {
        let snapshot: Vec<Vec<u8>> = item_lens
            .iter()
            .enumerate()
            .map(|(idx, &len)| vec![u8::try_from(idx % 251).unwrap(); len])
            .collect();
        let owner_limits = OwnerAggregateLimits {
            max_objects_per_window: 10_000,
            max_bytes_per_window: 10_000_000,
            window_ms: 60_000,
            max_concurrent_fetches: 1,
        };
        let ceilings = ShareServingLimits {
            max_objects_per_fetch: max_objects,
            max_bytes_per_fetch: 10_000_000,
            max_requests_per_minute: 100,
        };
        let mut serving = SnapshotServing::new(owner_limits, ceilings);
        let ctx = SnapshotReadContext {
            owner: "owner-1",
            share: "share-1",
            reader: "reader-1",
            owner_tuned_limits: None,
            now_ms,
        };

        let mut collected = Vec::new();
        let mut cursor = 0_u64;
        loop {
            let page = serving.serve_page(&ctx, &snapshot, cursor).unwrap();
            collected.extend(page.objects.iter().cloned());
            match page.fetch.resume_from {
                Some(next) => {
                    prop_assert!(page.fetch.capped_by.is_some());
                    prop_assert!(next > cursor);
                    cursor = next;
                }
                None => {
                    prop_assert!(page.fetch.capped_by.is_none());
                    break;
                }
            }
        }
        prop_assert_eq!(collected, snapshot.clone());

        // Out-of-range resume returns an empty complete page without panicking.
        let past_end = u64::try_from(item_lens.len()).unwrap().saturating_add(5);
        let empty_page = serving.serve_page(&ctx, &snapshot, past_end).unwrap();
        prop_assert!(empty_page.objects.is_empty());
        prop_assert!(empty_page.fetch.resume_from.is_none());

        // Concurrency cap=1 refuses a second in-flight fetch until ended.
        serving.begin_owner_fetch("owner-1").unwrap();
        prop_assert_eq!(
            serving.begin_owner_fetch("owner-1"),
            Err(ServingRefusal::OwnerConcurrencyExceeded)
        );
        serving.end_owner_fetch("owner-1");
        serving.prune(now_ms.saturating_add(120_000));
    }

    /// `encode_thin_frame` / `decode_thin_frame` round-trip `ThinMessage`
    /// frames under `THIN_MAX_FRAME_BYTES`, refuse `BulkBackfill` QoS, and
    /// reject oversized `DisplayStrip` payloads.
    #[test]
    fn prop_thin_codec_roundtrip_bulk_refusal_and_strip_bounds(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        room_id in "[a-z0-9][a-z0-9_-]{0,20}",
        qos in arb_qos_non_bulk(),
        sync_state in arb_sync_state(),
        extra_bytes in 1_usize..128_usize,
    ) {
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch,
            head_seq,
            sync_state: sync_state.wire(),
        };
        let encoded =
            encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
                .unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded, msg);

        // BulkBackfill QoS is forbidden on the thin profile.
        prop_assert!(
            encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::BulkBackfill,
                sync_state,
                &ThinMessage::UnsubscribeRoom { room_id: room_id.clone() },
            )
            .is_err()
        , "expected match");

        // Oversized DisplayStrip fails validation.
        let strip = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 32,
            height: 16,
            rgb565_bytes: vec![0xA5_u8; THIN_MAX_DISPLAY_STRIP_BYTES + extra_bytes],
        };
        prop_assert!(strip.validate().is_err());
    }
}
