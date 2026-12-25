//! Property-based tests for `id_sync::thin_codec` covering canonical
//! `encode_thin_frame`/`decode_thin_frame` round-trips, `BulkBackfill`
//! rejection, `THIN_MAX_FRAME_BYTES` oversize rejection, trailing bytes,
//! and truncation (#4406).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::FrameError;
use proptest::prelude::*;

fn allowed_qos_strategy() -> impl Strategy<Value = QosTier> {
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// All allowed `QosTier` + `SyncState` combinations round-trip cleanly
    /// through `encode_thin_frame` / `decode_thin_frame`, preserve metadata,
    /// and stay within `THIN_MAX_FRAME_BYTES`.
    #[test]
    fn thin_frame_roundtrip_and_metadata_invariants(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in allowed_qos_strategy(),
        sync_state in sync_state_strategy(),
        room_id in "[a-z0-9_-]{1,16}",
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        form_id in any::<u32>(),
        action_id in any::<u32>(),
        resume in prop::collection::vec(any::<u8>(), 0..=24),
    ) {
        let msgs = [
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: Some(resume),
            },
            ThinMessage::UnsubscribeRoom {
                room_id: room_id.clone(),
            },
            ThinMessage::JournalHead {
                room_id: room_id.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id: form_id.to_string(),
                action_id: action_id.to_string(),
            },
        ];

        for msg in &msgs {
            let wire = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                msg,
            )
            .unwrap();
            prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

            let (frame, meta, decoded) = decode_thin_frame(&wire).unwrap();
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id.clone())));
            prop_assert_eq!(&decoded, msg);

            // Re-encoding the decoded message produces byte-identical output.
            let reencoded = encode_thin_frame(
                frame.sender,
                frame.stream_id,
                frame.sequence,
                frame.timestamp_ms,
                meta.qos,
                meta.sync_state,
                &decoded,
            )
            .unwrap();
            prop_assert_eq!(reencoded, wire);
        }
    }

    /// `QosTier::BulkBackfill` is forbidden on the thin profile, and
    /// `decode_thin_frame` rejects oversize, trailing-byte, and truncated
    /// inputs fail-closed.
    #[test]
    fn thin_frame_error_paths_fail_closed(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in sync_state_strategy(),
        room_id in "[a-z0-9_-]{1,12}",
        extra_bytes in prop::collection::vec(any::<u8>(), 1..=8),
        oversize_delta in 1usize..=64,
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };

        // BulkBackfill is always rejected.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        )
        .unwrap_err();
        prop_assert!(matches!(bulk_err, ThinCodecError::Invalid(_)));

        // Valid wire frame -> adding trailing bytes triggers Trailing(n).
        let wire = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::ControlCritical,
            sync_state,
            &msg,
        )
        .unwrap();
        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&extra_bytes);
        if with_trailing.len() <= THIN_MAX_FRAME_BYTES {
            prop_assert_eq!(
                decode_thin_frame(&with_trailing).unwrap_err(),
                ThinCodecError::Trailing(extra_bytes.len())
            );
        }

        // Truncating a valid wire frame triggers Frame(Truncated).
        if wire.len() > 1 {
            let truncated = &wire[..wire.len() - 1];
            prop_assert_eq!(
                decode_thin_frame(truncated).unwrap_err(),
                ThinCodecError::Frame(FrameError::Truncated)
            );
        }

        // Oversized buffer > THIN_MAX_FRAME_BYTES is rejected before parsing.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + oversize_delta];
        prop_assert_eq!(
            decode_thin_frame(&oversized).unwrap_err(),
            ThinCodecError::Oversized(oversized.len())
        );
    }
}
