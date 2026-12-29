//! Property-based tests for `id_sync::thin_codec`.
//!
//! Covers canonical `encode_thin_frame` / `decode_thin_frame` round-trip and
//! byte-for-byte re-encoding determinism across all seven `ThinMessage`
//! variants, `QosTier::BulkBackfill` refusal, trailing-byte and prefix-truncation
//! rejection, `THIN_MAX_FRAME_BYTES` oversized guard, and panic-free decoding
//! of arbitrary fuzz bytes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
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

fn arb_label() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn arb_valid_thin_message(
    room_id: String,
    sync_state: SyncState,
) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id.clone();
    let r2 = room_id.clone();
    let r3 = room_id.clone();
    let r4 = room_id.clone();
    let r5 = room_id.clone();
    let r6 = room_id;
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
            prop::collection::vec(arb_label(), 0..=4),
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
            prop::collection::vec(arb_label(), 0..=4),
            prop::collection::vec(arb_label(), 0..=4),
        )
            .prop_map(move |(epoch, seq, joined, left)| {
                ThinMessage::PresenceDelta {
                    room_id: r3.clone(),
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state: ss,
                }
            }),
        (any::<u64>(), any::<u64>()).prop_map(move |(epoch, head_seq)| ThinMessage::JournalHead {
            room_id: r4.clone(),
            epoch,
            head_seq,
            sync_state: ss,
        }),
        (any::<u64>(), arb_label(), arb_label()).prop_map(
            move |(correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id: r5.clone(),
                correlation_seq,
                form_id,
                action_id,
            }
        ),
        (
            any::<u32>(),
            1u16..=6u16,
            any::<u16>(),
            1u16..=12u16,
            1u16..=6u16,
        )
            .prop_map(move |(frame_id, strip_count, y_offset, width, height)| {
                let len = usize::from(width) * usize::from(height) * 2;
                ThinMessage::DisplayStrip {
                    room_id: r6.clone(),
                    frame_id,
                    strip_index: 0,
                    strip_count,
                    y_offset,
                    width,
                    height,
                    rgb565_bytes: vec![0xa5; len],
                }
            }),
    ]
}

proptest! {
    #[test]
    fn canonical_encode_decode_round_trip_and_reencode_determinism(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        (msg, sync_state) in (arb_label(), arb_sync_state()).prop_flat_map(|(r, s)| {
            arb_valid_thin_message(r, s).prop_map(move |m| (m, s))
        }),
    ) {
        let encoded = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg).unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, None);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(
            meta.interest,
            Some(InterestScope::SingleRoom(msg.room_id().to_owned()))
        );
        prop_assert_eq!(&decoded, &msg);

        // Re-encoding the decoded message produces identical canonical bytes.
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
        prop_assert_eq!(reencoded, encoded);
    }

    #[test]
    fn bulk_backfill_qos_is_always_forbidden(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        room_id in arb_label(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        )
        .unwrap_err();
        prop_assert!(matches!(err, ThinCodecError::Invalid(_)));
    }

    #[test]
    fn trailing_bytes_and_strict_prefix_truncations_are_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_label(),
        suffix in prop::collection::vec(any::<u8>(), 1..=24),
        cut_ratio in 0usize..100usize,
    ) {
        let msg = ThinMessage::JournalHead {
            room_id,
            epoch: 1,
            head_seq: 7,
            sync_state: sync_state.wire(),
        };
        let encoded = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg).unwrap();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&suffix);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());

        let cut = (encoded.len() * cut_ratio) / 100;
        let cut = cut.min(encoded.len().saturating_sub(1));
        prop_assert!(decode_thin_frame(&encoded[..cut]).is_err());
    }

    #[test]
    fn oversized_frames_are_rejected_and_random_bytes_never_panic(
        extra in 1usize..=64usize,
        fill in any::<u8>(),
        fuzz in prop::collection::vec(any::<u8>(), 0..=1100),
    ) {
        let oversized = vec![fill; THIN_MAX_FRAME_BYTES + extra];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra))
        );

        // Arbitrary byte streams must decode or return a typed error without panicking.
        let _ = decode_thin_frame(&fuzz);
    }
}
