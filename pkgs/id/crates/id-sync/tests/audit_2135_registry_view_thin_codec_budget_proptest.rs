#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Cross-module property-based integration tests for `registry_view`,
//! `thin_codec`, and `receive_budget` in `id-sync`.
//!
//! Covers `normalized_name` idempotence and empty-query behavior, `thin_codec`
//! canonical frame round-trips and `BulkBackfill`/oversized rejections, and
//! `ReceiveBudget` atomic admission plus `ReceiveHeadroomMetrics` accounting.

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::registry_view::{RegistryFilter, normalized_name, query};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn valid_qos_strategy() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #[test]
    fn prop_registry_view_normalized_name_is_idempotent_and_empty_query_clean(
        raw in "[a-zA-Z0-9 _-]{0,48}",
        now in any::<u64>(),
    ) {
        let once = normalized_name(&raw);
        let twice = normalized_name(&once);
        prop_assert_eq!(once, twice);

        let filter = RegistryFilter {
            q: raw,
            tag: None,
            occupancy: None,
        };
        let view = query(&[], &filter, now);
        prop_assert_eq!(view.now, now);
        prop_assert!(view.lists.is_empty());
        prop_assert!(view.refused.is_empty());
        prop_assert!(view.rows.is_empty());
    }

    #[test]
    fn prop_thin_codec_roundtrip_and_bulk_backfill_or_oversized_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in valid_qos_strategy(),
        sync_state in sync_state_strategy(),
        room_id in "[a-zA-Z0-9_-]{1,24}",
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=THIN_MAX_RESUME_TOKEN_BYTES)),
        extra_bytes in 1_usize..64_usize,
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token,
        };

        // BulkBackfill QoS is always forbidden on Thin profile.
        prop_assert!(matches!(
            encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::BulkBackfill,
                sync_state,
                &msg,
            ),
            Err(ThinCodecError::Invalid(_))
        ));

        let wire = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )?;
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&wire)?;
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded, msg);

        // Oversized buffer > THIN_MAX_FRAME_BYTES is rejected before parsing.
        let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + extra_bytes];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra_bytes))
        );
    }

    #[test]
    fn prop_receive_budget_atomic_accept_and_metrics_conservation(
        max_objects in 1_u64..100_u64,
        max_bytes in 10_u64..10_000_u64,
        steps in prop::collection::vec((1_u64..30_u64, 1_u64..2000_u64), 1..15),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objs = 0_u64;
        let mut accepted_bytes = 0_u64;

        for (objs, bytes) in steps {
            let before_objs = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();
            let can = budget.can_accept(objs, bytes);
            match budget.accept_recorded(objs, bytes, &mut metrics) {
                Ok(()) => {
                    prop_assert!(can);
                    accepted_objs += objs;
                    accepted_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), before_objs - objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes - bytes);
                }
                Err(pause) => {
                    prop_assert!(!can);
                    // Failed accept must leave remaining budget completely unchanged.
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                    prop_assert!(!pause.code().is_empty());
                }
            }
        }

        prop_assert_eq!(accepted_objs + budget.remaining_objects(), max_objects);
        prop_assert_eq!(accepted_bytes + budget.remaining_bytes(), max_bytes);
        prop_assert_eq!(
            metrics.receive_pause_count(ReceivePause::ObjectLimit)
                + metrics.receive_pause_count(ReceivePause::ByteLimit),
            metrics.total_pauses()
        );
        prop_assert_eq!(
            metrics.total_pauses() + metrics.total_freshness_refusals(),
            metrics.total_events()
        );
    }
}
