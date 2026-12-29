//! Property-based audit tests for `id_sync::thin_codec` (Refs #27689, Refs #28004).

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError,
    ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn allowed_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn any_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn boundary_u64() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0u64), Just(1u64), Just(u64::MAX), any::<u64>()]
}

fn room_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn thin_msg_strategy() -> impl Strategy<Value = ThinMessage> {
    prop_oneof![
        (
            room_strategy(),
            prop::option::of(prop::collection::vec(
                any::<u8>(),
                0..=THIN_MAX_RESUME_TOKEN_BYTES,
            )),
        )
            .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
                room_id,
                resume_token,
            }),
        room_strategy().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_encode_decode_roundtrip_is_canonical_and_preserves_metadata(
        sender in any::<[u8; 32]>(),
        stream_id in boundary_u64(),
        sequence in boundary_u64(),
        timestamp_ms in boundary_u64(),
        qos in allowed_qos(),
        sync_state in any_sync_state(),
        msg in thin_msg_strategy(),
    ) {
        let Ok(encoded_first) = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) else {
            return Err(TestCaseError::fail("encode_thin_frame failed"));
        };
        let Ok(encoded_second) = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) else {
            return Err(TestCaseError::fail("second encode_thin_frame failed"));
        };
        prop_assert_eq!(encoded_first.clone(), encoded_second);
        prop_assert!(encoded_first.len() <= THIN_MAX_FRAME_BYTES);

        let Ok((frame, meta, decoded_msg)) = decode_thin_frame(&encoded_first) else {
            return Err(TestCaseError::fail("decode_thin_frame failed"));
        };
        prop_assert_eq!(frame.sender, sender);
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
        prop_assert_eq!(decoded_msg, msg);
    }

    #[test]
    fn prop_bulk_backfill_qos_is_always_forbidden(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in any_sync_state(),
        msg in thin_msg_strategy(),
    ) {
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
    fn prop_trailing_bytes_are_rejected(
        sender in any::<[u8; 32]>(),
        qos in allowed_qos(),
        sync_state in any_sync_state(),
        msg in thin_msg_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let Ok(mut encoded) = encode_thin_frame(sender, 1, 2, 3, qos, sync_state, &msg) else {
            return Err(TestCaseError::fail("encode failed"));
        };
        prop_assume!(encoded.len().saturating_add(trailing.len()) <= THIN_MAX_FRAME_BYTES);
        encoded.extend_from_slice(&trailing);
        let res = decode_thin_frame(&encoded);
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_truncated_frame_is_always_rejected(
        sender in any::<[u8; 32]>(),
        qos in allowed_qos(),
        sync_state in any_sync_state(),
        msg in thin_msg_strategy(),
        cut_ratio in 0usize..100,
    ) {
        let Ok(encoded) = encode_thin_frame(sender, 1, 2, 3, qos, sync_state, &msg) else {
            return Err(TestCaseError::fail("encode failed"));
        };
        prop_assume!(!encoded.is_empty());
        let cut = cut_ratio % encoded.len();
        let truncated = &encoded[..cut];
        let res = decode_thin_frame(truncated);
        prop_assert!(res.is_err());
    }

    #[test]
    fn prop_oversized_frames_rejected_before_parsing(
        extra in 1usize..64,
        fill in any::<u8>(),
    ) {
        let total = THIN_MAX_FRAME_BYTES.saturating_add(extra);
        let bytes = vec![fill; total];
        prop_assert_eq!(decode_thin_frame(&bytes), Err(ThinCodecError::Oversized(total)));
    }
}

#[test]
fn boundary_thin_codec_constants_and_error_display() {
    assert!(THIN_MAX_FRAME_BYTES > 0);
    assert!(THIN_MAX_DISPLAY_STRIP_BYTES > 0);
    assert!(ESP32_MAX_FRAME_RAM_STRIP_BYTES > 0);
    assert!(THIN_MAX_LABEL_BYTES > 0);
    assert!(THIN_MAX_PRESENCE_ITEMS > 0);
    assert!(THIN_MAX_RESUME_TOKEN_BYTES > 0);

    let errors = [
        ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES.saturating_add(1)),
        ThinCodecError::Trailing(4),
        ThinCodecError::NonCanonical,
        ThinCodecError::Invalid("bad field".to_owned()),
    ];
    for err in errors {
        assert!(!format!("{err}").is_empty());
    }
}
