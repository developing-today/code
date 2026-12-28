//! Property-based tests for `id_sync::thin_codec`.
//!
//! Covers canonical `encode_thin_frame` / `decode_thin_frame` round-trips,
//! `FrameMetadata` projection (`WireProfile::Thin`, `InterestScope::SingleRoom`),
//! `QosTier::BulkBackfill` refusal, pre-parse `THIN_MAX_FRAME_BYTES` cap,
//! trailing-byte and truncation rejection, and panic-free decoding of arbitrary bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::FrameError;
use proptest::prelude::*;

fn valid_thin_qos_strategy() -> impl Strategy<Value = QosTier> {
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

fn valid_id_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn thin_message_strategy(
    room_id: String,
    sync_state: SyncState,
) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id.clone();
    let r2 = room_id.clone();
    let r3 = room_id.clone();
    let r4 = room_id.clone();
    let r5 = room_id;
    let ss = sync_state.wire();

    prop_oneof![
        prop::option::of(prop::collection::vec(
            any::<u8>(),
            0..=THIN_MAX_RESUME_TOKEN_BYTES
        ))
        .prop_map(move |resume_token| ThinMessage::SubscribeRoom {
            room_id: r0.clone(),
            resume_token,
        }),
        Just(ThinMessage::UnsubscribeRoom { room_id: r1 }),
        (
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(valid_id_strategy(), 0..=4),
            prop::collection::vec(any::<u8>(), 0..=THIN_MAX_RESUME_TOKEN_BYTES),
        )
            .prop_map(move |(epoch, head_seq, presence, resume_token)| {
                ThinMessage::SnapshotJoin {
                    room_id: r2.clone(),
                    epoch,
                    head_seq,
                    presence,
                    resume_token,
                }
            }),
        (
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(valid_id_strategy(), 0..=4),
            prop::collection::vec(valid_id_strategy(), 0..=4),
        )
            .prop_map(
                move |(epoch, seq, joined, left)| ThinMessage::PresenceDelta {
                    room_id: r3.clone(),
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state: ss,
                }
            ),
        (any::<u64>(), any::<u64>()).prop_map(move |(epoch, head_seq)| ThinMessage::JournalHead {
            room_id: r4.clone(),
            epoch,
            head_seq,
            sync_state: ss,
        }),
        (any::<u64>(), valid_id_strategy(), valid_id_strategy()).prop_map(
            move |(correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id: r5.clone(),
                correlation_seq,
                form_id,
                action_id,
            }
        ),
    ]
}

proptest! {
    #[test]
    fn encode_decode_thin_frame_roundtrip_preserves_envelope_and_metadata(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in valid_thin_qos_strategy(),
        (room_id, sync_state, msg) in (valid_id_strategy(), sync_state_strategy())
            .prop_flat_map(|(r, s)| (Just(r.clone()), Just(s), thin_message_strategy(r, s))),
    ) {
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )
        .unwrap();

        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, None);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded_msg, msg);
    }

    #[test]
    fn bulk_backfill_qos_is_always_rejected(
        sender in any::<[u8; 32]>(),
        room_id in valid_id_strategy(),
        sync_state in sync_state_strategy(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let err = encode_thin_frame(
            sender,
            1,
            1,
            1,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        )
        .unwrap_err();
        prop_assert!(matches!(err, ThinCodecError::Invalid(_)));
    }

    #[test]
    fn oversized_raw_bytes_rejected_before_parse(
        extra in 1usize..=256usize,
        fill in any::<u8>(),
    ) {
        let len = THIN_MAX_FRAME_BYTES + extra;
        let bytes = vec![fill; len];
        let err = decode_thin_frame(&bytes).unwrap_err();
        prop_assert_eq!(err, ThinCodecError::Oversized(len));
    }

    #[test]
    fn trailing_bytes_and_truncation_are_rejected(
        sender in any::<[u8; 32]>(),
        room_id in valid_id_strategy(),
        qos in valid_thin_qos_strategy(),
        sync_state in sync_state_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let encoded = encode_thin_frame(sender, 7, 9, 1234, qos, sync_state, &msg).unwrap();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        if with_trailing.len() <= THIN_MAX_FRAME_BYTES {
            let err = decode_thin_frame(&with_trailing).unwrap_err();
            prop_assert_eq!(err, ThinCodecError::Trailing(trailing.len()));
        }

        prop_assert_eq!(
            decode_thin_frame(&[]),
            Err(ThinCodecError::Frame(FrameError::Truncated))
        );

        let half = encoded.len() / 2;
        prop_assert!(decode_thin_frame(&encoded[..half]).is_err());
    }

    #[test]
    fn arbitrary_bounded_bytes_never_panic(
        raw in prop::collection::vec(any::<u8>(), 0..=THIN_MAX_FRAME_BYTES),
    ) {
        if let Ok((frame, meta, msg)) = decode_thin_frame(&raw) {
            let reencoded = encode_thin_frame(
                frame.sender,
                frame.stream_id,
                frame.sequence,
                frame.timestamp_ms,
                meta.qos,
                meta.sync_state,
                &msg,
            );
            prop_assert!(reencoded.is_ok());
            prop_assert!(reencoded.unwrap().len() <= THIN_MAX_FRAME_BYTES);
        }
    }
}
