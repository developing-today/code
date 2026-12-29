//! All-variant `ThinFrame` round-trip, recipient encoding, truncation/trailing-byte
//! rejection, and payload bound validation tests for `id-wire` (Refs #27689).

use id_wire::{
    THIN_MAX_RESUME_TOKEN_BYTES, ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, encode_thin_frame_ref, validate_message,
};

#[test]
fn all_seven_thin_message_variants_roundtrip_via_encode_ref_and_decode() {
    let room = "room-alpha".to_owned();
    let messages = vec![
        ThinMessage::SubscribeRoom {
            room_id: room.clone(),
            resume_token: Some(vec![0xDE, 0xAD, 0xBE, 0xEF]),
        },
        ThinMessage::UnsubscribeRoom {
            room_id: room.clone(),
        },
        ThinMessage::SnapshotJoin {
            room_id: room.clone(),
            epoch: 3,
            head_seq: 42,
            presence: vec!["alice".to_owned(), "bob".to_owned()],
            resume_token: vec![1, 2, 3, 4],
        },
        ThinMessage::PresenceDelta {
            room_id: room.clone(),
            epoch: 3,
            seq: 43,
            joined: vec!["carol".to_owned()],
            left: vec!["bob".to_owned()],
            sync_state: ThinSyncState::Live.wire(),
        },
        ThinMessage::JournalHead {
            room_id: room.clone(),
            epoch: 3,
            head_seq: 44,
            sync_state: ThinSyncState::Stale.wire(),
        },
        ThinMessage::ConfirmAct {
            room_id: room.clone(),
            correlation_seq: 9,
            form_id: "gate".to_owned(),
            action_id: "approve".to_owned(),
        },
        ThinMessage::DisplayStrip {
            room_id: room.clone(),
            frame_id: 7,
            strip_index: 0,
            strip_count: 2,
            y_offset: 0,
            width: 4,
            height: 2,
            rgb565_bytes: vec![0xAA; 16],
        },
    ];

    for (idx, msg) in messages.into_iter().enumerate() {
        assert_eq!(msg.room_id(), "room-alpha");
        let recipient = if idx % 2 == 0 {
            None
        } else {
            Some([0x33u8; 32])
        };
        // The decoder enforces frame/message sync_state agreement for
        // PresenceDelta and JournalHead on current main: the frame carries
        // the message's embedded state for those variants.
        let frame_sync = match &msg {
            ThinMessage::PresenceDelta { sync_state, .. }
            | ThinMessage::JournalHead { sync_state, .. } => {
                ThinSyncState::from_wire(*sync_state).unwrap_or(ThinSyncState::Live)
            }
            _ => ThinSyncState::Live,
        };
        let frame = ThinFrame {
            sender: [0x11u8; 32],
            recipient,
            stream_id: 5,
            sequence: u64::try_from(idx + 1).unwrap_or(1),
            timestamp_ms: 1_700_000_000_000,
            qos: ThinQos::StateReliable,
            sync_state: frame_sync,
            message: msg,
        };

        let encoded_owned = encode_thin_frame(&frame);
        let encoded_ref = encode_thin_frame_ref(
            frame.sender,
            frame.recipient,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            frame.qos,
            frame.sync_state,
            &frame.message,
        );
        assert_eq!(encoded_owned, encoded_ref);

        if let Ok(bytes) = encoded_owned {
            let decoded = decode_thin_frame(&bytes);
            assert_eq!(decoded, Ok(frame));
        } else {
            assert!(
                encoded_owned.is_ok(),
                "valid ThinFrame variant failed to encode"
            );
        }
    }
}

#[test]
fn decode_rejects_truncated_and_trailing_byte_frames() {
    let frame = ThinFrame {
        sender: [0x22u8; 32],
        recipient: None,
        stream_id: 1,
        sequence: 10,
        timestamp_ms: 1_700_000_001_000,
        qos: ThinQos::ControlCritical,
        sync_state: ThinSyncState::OfflineAuthored,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 99,
            sync_state: ThinSyncState::OfflineAuthored.wire(),
        },
    };

    let Ok(bytes) = encode_thin_frame(&frame) else {
        assert!(encode_thin_frame(&frame).is_ok());
        return;
    };
    assert!(!bytes.is_empty());

    let truncated = &bytes[..bytes.len() - 1];
    assert_eq!(decode_thin_frame(truncated), Err(ThinWireError::Truncated));

    let mut with_trailing = bytes.clone();
    with_trailing.push(0x00);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinWireError::Trailing(1))
    );
}

#[test]
fn validation_rejects_oversized_resume_token_and_inconsistent_display_strips() {
    let oversized_token = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0u8; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert!(validate_message(&oversized_token).is_err());

    let zero_strip_count = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 0,
        y_offset: 0,
        width: 2,
        height: 2,
        rgb565_bytes: vec![0u8; 8],
    };
    assert!(matches!(
        validate_message(&zero_strip_count),
        Err(ThinWireError::Invalid(_))
    ));

    let out_of_range_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 2,
        strip_count: 2,
        y_offset: 0,
        width: 2,
        height: 2,
        rgb565_bytes: vec![0u8; 8],
    };
    assert!(matches!(
        validate_message(&out_of_range_strip),
        Err(ThinWireError::Invalid(_))
    ));

    let mismatched_pixels = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 4,
        height: 4,
        rgb565_bytes: vec![0u8; 8],
    };
    assert!(matches!(
        validate_message(&mismatched_pixels),
        Err(ThinWireError::Invalid(_))
    ));
}
