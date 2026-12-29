#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES,
    THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage,
    ThinQos, ThinSyncState, ThinWireError, decode_thin_frame, decode_thin_message,
    encode_thin_frame, encode_thin_message, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let s = core::str::from_utf8(pair).unwrap();
            u8::from_str_radix(s, 16).unwrap()
        })
        .collect()
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_identically() {
    for (name, hex) in [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex_bytes(hex);
        let decoded = decode_thin_frame(&raw).unwrap_or_else(|e| panic!("{name}: {e}"));
        let reencoded = encode_thin_frame(&decoded).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            reencoded, raw,
            "golden vector round-trip mismatch for {name}"
        );
    }
}

#[test]
fn qos_and_sync_state_wire_discriminants_reject_out_of_range_bytes() {
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    // BulkBackfill (3) is explicitly forbidden on WireProfile::Thin.
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::from_wire(255), None);

    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
}

#[test]
fn all_seven_thin_message_variants_round_trip_through_frame_codec() {
    let variants = [
        ThinMessage::SubscribeRoom {
            room_id: "lobby".to_string(),
            resume_token: Some(vec![0xaa, 0xbb, 0xcc]),
        },
        ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_string(),
        },
        ThinMessage::SnapshotJoin {
            room_id: "lobby".to_string(),
            epoch: 3,
            head_seq: 42,
            presence: vec!["alice".to_string(), "bob".to_string()],
            resume_token: vec![1, 2, 3, 4],
        },
        ThinMessage::PresenceDelta {
            room_id: "lobby".to_string(),
            epoch: 3,
            seq: 43,
            joined: vec!["carol".to_string()],
            left: vec!["bob".to_string()],
            sync_state: ThinSyncState::Live.wire(),
        },
        ThinMessage::JournalHead {
            room_id: "lobby".to_string(),
            epoch: 3,
            head_seq: 44,
            sync_state: ThinSyncState::Stale.wire(),
        },
        ThinMessage::ConfirmAct {
            room_id: "lobby".to_string(),
            correlation_seq: 7,
            form_id: "door".to_string(),
            action_id: "open".to_string(),
        },
        ThinMessage::DisplayStrip {
            room_id: "lobby".to_string(),
            frame_id: 9,
            strip_index: 0,
            strip_count: 4,
            y_offset: 0,
            width: 8,
            height: 2,
            rgb565_bytes: vec![0xf8; 32],
        },
    ];

    for (idx, msg) in variants.into_iter().enumerate() {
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
            sender: [0x11; 32],
            recipient: if idx % 2 == 0 { None } else { Some([0x22; 32]) },
            stream_id: 1,
            sequence: (idx + 1) as u64,
            timestamp_ms: 1_700_000_000_000 + idx as u64,
            qos: ThinQos::StateReliable,
            sync_state: frame_sync,
            message: msg,
        };
        let bytes = encode_thin_frame(&frame).unwrap();
        let decoded = decode_thin_frame(&bytes).unwrap();
        assert_eq!(decoded, frame);
    }
}

#[test]
fn identifier_hygiene_and_mcu_bounds_reject_malformed_inputs() {
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\u{200b}'));
    assert!(is_forbidden_id_char('\0'));
    assert!(!is_forbidden_id_char('a'));

    assert!(validate_room_id("room-42_ok").is_ok());
    assert!(matches!(
        validate_room_id(""),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id("bad room"),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id("bad\u{202e}room"),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_label("   "),
        Err(ThinWireError::Invalid(_))
    ));

    let too_many_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_string(),
        epoch: 1,
        head_seq: 1,
        presence: (0..=THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i}"))
            .collect(),
        resume_token: vec![1],
    };
    assert_eq!(
        too_many_presence.validate(),
        Err(ThinWireError::PresenceFull)
    );

    let long_token = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_string(),
        resume_token: Some(vec![0u8; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert!(matches!(
        long_token.validate(),
        Err(ThinWireError::Invalid(_))
    ));

    let oversized_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_string(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    assert_eq!(
        oversized_strip.validate(),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );
}

#[test]
fn cursor_and_decoder_reject_non_canonical_varint_truncation_and_trailing_bytes() {
    // Non-canonical varint: 0x80 0x00 encodes 0 over two bytes.
    let mut non_canon = Cursor::new(&[0x80, 0x00]);
    assert_eq!(non_canon.take_varint(64), Err(ThinWireError::NonCanonical));

    let mut truncated = Cursor::new(&[0x81]);
    assert_eq!(truncated.take_varint(64), Err(ThinWireError::Truncated));

    let msg = ThinMessage::UnsubscribeRoom {
        room_id: "lobby".to_string(),
    };
    let mut encoded = Vec::new();
    encode_thin_message(&msg, &mut encoded);
    encoded.push(0x99);
    assert_eq!(
        decode_thin_message(&encoded),
        Err(ThinWireError::Trailing(1))
    );
}
