//! Property-based audit tests for `id_sync::thin_codec` covering canonical
//! `encode_thin_frame` / `decode_thin_frame` round-trips, `FrameMetadata`
//! invariants (`WireProfile::Thin`, `InterestScope::SingleRoom`),
//! `QosTier::BulkBackfill` refusal, `THIN_MAX_FRAME_BYTES` oversized guard,
//! trailing/truncated refusal, and panic-free fuzz decoding
//! (Refs #4406, Refs #25105).

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::{FrameKind, SCHEMA_MAJOR};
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

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn arb_thin_message(room_id: String) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id;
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
    ]
}

proptest! {
    #[test]
    fn thin_frame_round_trip_preserves_header_metadata_and_message(
        sender in prop::array::uniform32(any::<u8>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        (room_id, msg) in arb_room_id().prop_flat_map(|r| (Just(r.clone()), arb_thin_message(r))),
    ) {
        let encoded = match encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode_thin_frame failed: {err}"))),
        };
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = match decode_thin_frame(&encoded) {
            Ok(tuple) => tuple,
            Err(err) => return Err(TestCaseError::fail(format!("decode_thin_frame failed: {err}"))),
        };

        prop_assert_eq!(frame.major, SCHEMA_MAJOR);
        prop_assert_eq!(frame.kind, FrameKind::Direct.wire());
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, None);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded_msg.clone(), msg);

        // Canonical re-encoding is byte-for-byte identical.
        let re_encoded = match encode_thin_frame(
            frame.sender,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            meta.qos,
            meta.sync_state,
            &decoded_msg,
        ) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("re-encode failed: {err}"))),
        };
        prop_assert_eq!(re_encoded, encoded);
    }

    #[test]
    fn bulk_backfill_qos_is_always_refused_by_thin_profile(
        sender in prop::array::uniform32(any::<u8>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        room_id in arb_room_id(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let res = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        );
        prop_assert!(matches!(res, Err(ThinCodecError::Invalid(_))));
    }

    #[test]
    fn trailing_bytes_truncation_and_oversized_buffers_are_refused(
        sender in prop::array::uniform32(any::<u8>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_room_id(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        over_delta in 1usize..=64,
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let encoded = match encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };

        // Appending trailing bytes must fail (Trailing or Oversized if > THIN_MAX_FRAME_BYTES).
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());

        // Truncating the final byte must fail.
        if !encoded.is_empty() {
            prop_assert!(decode_thin_frame(&encoded[..encoded.len() - 1]).is_err());
        }

        // Buffers strictly exceeding THIN_MAX_FRAME_BYTES are rejected as Oversized.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + over_delta];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + over_delta))
        );
    }

    #[test]
    fn decode_thin_frame_never_panics_on_arbitrary_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..=1200),
    ) {
        let _ = decode_thin_frame(&raw);
    }
}
