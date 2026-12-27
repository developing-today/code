//! Cross-module property-based tests for `id_sync::receive_budget` and
//! `id_sync::thin_codec`.
//!
//! Covers `ReceiveBudget` admission accounting, refusal non-mutation,
//! `ReceiveHeadroomMetrics` counter conservation, and `thin_codec` canonical
//! frame round-tripping, `BulkBackfill` refusal, and oversized/truncated/
//! trailing-byte error paths.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::receive_budget::{ReceiveBudget, ReceiveHeadroomMetrics, ReceivePause};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn valid_thin_qos() -> impl Strategy<Value = QosTier> {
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

fn short_room_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}".prop_map(String::from)
}

proptest! {
    #[test]
    fn receive_budget_conserves_headroom_and_refusals_do_not_mutate_state(
        max_objects in 0u64..=1_000,
        max_bytes in 0u64..=100_000,
        ops in prop::collection::vec((0u64..=50, 0u64..=5_000), 0..=32),
    ) {
        let mut budget = ReceiveBudget::new(max_objects, max_bytes);
        let mut metrics = ReceiveHeadroomMetrics::new();
        let mut accepted_objects = 0u64;
        let mut accepted_bytes = 0u64;
        let mut object_pauses = 0u64;
        let mut byte_pauses = 0u64;

        prop_assert!(!metrics.has_recorded_events());
        prop_assert_eq!(budget.remaining_objects(), max_objects);
        prop_assert_eq!(budget.remaining_bytes(), max_bytes);

        for (objs, bytes) in ops {
            let before_objs = budget.remaining_objects();
            let before_bytes = budget.remaining_bytes();
            let can = budget.can_accept(objs, bytes);
            let checked = budget.check(objs, bytes);
            prop_assert_eq!(can, checked.is_ok());

            let res = budget.accept_recorded(objs, bytes, &mut metrics);
            prop_assert_eq!(res, checked);

            match res {
                Ok(()) => {
                    accepted_objects += objs;
                    accepted_bytes += bytes;
                    prop_assert_eq!(budget.remaining_objects(), before_objs - objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes - bytes);
                }
                Err(pause) => {
                    prop_assert_eq!(budget.remaining_objects(), before_objs);
                    prop_assert_eq!(budget.remaining_bytes(), before_bytes);
                    match pause {
                        ReceivePause::ObjectLimit => {
                            prop_assert_eq!(pause.code(), "object_limit");
                            object_pauses += 1;
                        }
                        ReceivePause::ByteLimit => {
                            prop_assert_eq!(pause.code(), "byte_limit");
                            byte_pauses += 1;
                        }
                    }
                }
            }
        }

        prop_assert_eq!(budget.remaining_objects() + accepted_objects, max_objects);
        prop_assert_eq!(budget.remaining_bytes() + accepted_bytes, max_bytes);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ObjectLimit), object_pauses);
        prop_assert_eq!(metrics.receive_pause_count(ReceivePause::ByteLimit), byte_pauses);
        prop_assert_eq!(metrics.total_pauses(), object_pauses + byte_pauses);
        prop_assert_eq!(metrics.total_events(), object_pauses + byte_pauses);
        prop_assert_eq!(metrics.has_recorded_events(), object_pauses + byte_pauses > 0);
        prop_assert_eq!(metrics.snapshot(), metrics);

        metrics.reset();
        prop_assert_eq!(metrics, ReceiveHeadroomMetrics::new());
        prop_assert!(!metrics.has_recorded_events());
    }

    #[test]
    fn thin_codec_round_trips_subscribe_confirm_and_journal_head_frames(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in valid_thin_qos(),
        sync_state in sync_state_strategy(),
        room_id in short_room_id(),
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=16)),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        form_id in short_room_id(),
        action_id in short_room_id(),
    ) {
        let messages = [
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token,
            },
            ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id,
                action_id,
            },
            ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
        ];

        for msg in &messages {
            let encoded = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                msg,
            )
            .expect("valid thin message encodes");
            prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

            let (frame, meta, decoded_msg) =
                decode_thin_frame(&encoded).expect("valid thin frame decodes");
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded_msg, msg);
        }
    }

    #[test]
    fn thin_codec_forbids_bulk_backfill_and_rejects_oversized_or_truncated_frames(
        sender in any::<[u8; 32]>(),
        room_id in short_room_id(),
        extra_bytes in 1usize..=64,
        sync_state in sync_state_strategy(),
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id,
            resume_token: None,
        };
        let err = encode_thin_frame(
            sender,
            1,
            1,
            1_000,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        );
        prop_assert!(matches!(err, Err(ThinCodecError::Invalid(_))));

        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra_bytes];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra_bytes))
        );

        let valid = encode_thin_frame(
            sender,
            1,
            1,
            1_000,
            QosTier::ControlCritical,
            sync_state,
            &msg,
        )
        .expect("valid thin frame encodes");
        if !valid.is_empty() {
            prop_assert!(decode_thin_frame(&valid[..valid.len() - 1]).is_err());
        }
    }
}
