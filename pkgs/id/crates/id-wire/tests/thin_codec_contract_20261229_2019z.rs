//! Contract tests for `id-wire` `WireProfile::Thin` canonical postcard-v1
//! codec, `Cursor` varint bounds, and MCU payload limits (Refs #28004, #27689).

use std::error::Error;

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, ThinFrame,
    ThinMessage, ThinQos, ThinSyncState, ThinWireError, decode_thin_frame, decode_thin_message,
    encode_thin_frame, encode_thin_frame_ref, encode_thin_message, is_forbidden_id_char,
    push_varint, validate_label, validate_message, validate_room_id,
};

#[test]
fn all_seven_thin_message_variants_roundtrip_with_and_without_recipient()
-> Result<(), Box<dyn Error>> {
    let messages = [
        ThinMessage::SubscribeRoom {
            room_id: "room-0".to_owned(),
            resume_token: None,
        },
        ThinMessage::SubscribeRoom {
            room_id: "room-1".to_owned(),
            resume_token: Some(vec![0x01, 0x02, 0xFE, 0xFF]),
        },
        ThinMessage::UnsubscribeRoom {
            room_id: "room-2".to_owned(),
        },
        ThinMessage::SnapshotJoin {
            room_id: "room-3".to_owned(),
            epoch: 4,
            head_seq: 99,
            presence: vec!["alice".to_owned(), "bob".to_owned()],
            resume_token: vec![0xAA; 16],
        },
        ThinMessage::PresenceDelta {
            room_id: "room-4".to_owned(),
            epoch: 5,
            seq: 12,
            joined: vec!["carol".to_owned()],
            left: vec!["dave".to_owned()],
            sync_state: ThinSyncState::Stale.wire(),
        },
        ThinMessage::JournalHead {
            room_id: "room-5".to_owned(),
            epoch: 6,
            head_seq: 1_024,
            sync_state: ThinSyncState::OfflineAuthored.wire(),
        },
        ThinMessage::ConfirmAct {
            room_id: "room-6".to_owned(),
            correlation_seq: 77,
            form_id: "confirm-door".to_owned(),
            action_id: "unlock".to_owned(),
        },
        ThinMessage::DisplayStrip {
            room_id: "room-7".to_owned(),
            frame_id: 42,
            strip_index: 1,
            strip_count: 4,
            y_offset: 8,
            width: 8,
            height: 2,
            rgb565_bytes: vec![0xF8; 32],
        },
    ];

    for (idx, msg) in messages.iter().enumerate() {
        let sync_state = match msg {
            ThinMessage::PresenceDelta { sync_state, .. }
            | ThinMessage::JournalHead { sync_state, .. } => {
                ThinSyncState::from_wire(*sync_state).unwrap_or(ThinSyncState::Live)
            }
            _ => ThinSyncState::Live,
        };
        let recipient = if idx % 2 == 0 {
            None
        } else {
            Some([0x33; 32])
        };
        let frame = ThinFrame {
            sender: [0x11; 32],
            recipient,
            stream_id: 10,
            sequence: u64::try_from(idx + 1)?,
            timestamp_ms: 1_700_000_000_000 + u64::try_from(idx)?,
            qos: ThinQos::StateReliable,
            sync_state,
            message: msg.clone(),
        };

        let bytes = encode_thin_frame(&frame)?;
        let bytes_ref = encode_thin_frame_ref(
            frame.sender,
            frame.recipient,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            frame.qos,
            frame.sync_state,
            &frame.message,
        )?;
        assert_eq!(bytes, bytes_ref);
        assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);

        let decoded = decode_thin_frame(&bytes)?;
        assert_eq!(decoded, frame);
        assert_eq!(decoded.message.room_id(), msg.room_id());

        let mut payload = Vec::new();
        encode_thin_message(msg, &mut payload);
        let decoded_msg = decode_thin_message(&payload)?;
        assert_eq!(decoded_msg, *msg);
    }
    Ok(())
}

#[test]
fn qos_and_sync_state_wire_conversions_reject_out_of_range_bytes() {
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::from_wire(u8::MAX), None);

    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
    assert_eq!(ThinSyncState::from_wire(u8::MAX), None);
}

#[test]
fn identifier_hygiene_and_mcu_payload_bounds_are_strictly_enforced() {
    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\u{200b}'));
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\u{feff}'));
    assert!(!is_forbidden_id_char('a'));

    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    assert_eq!(validate_room_id(&max_room), Ok(()));
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id("room with space").is_err());
    assert!(validate_room_id("room\u{202e}bidi").is_err());

    let max_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    assert_eq!(validate_label(&max_label), Ok(()));
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    assert!(validate_label("   ").is_err());
    assert!(validate_label("ok\u{200d}zwj").is_err());

    let over_token = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0x00; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert!(validate_message(&over_token).is_err());

    let over_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: (0..=THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i}"))
            .collect(),
        resume_token: Vec::new(),
    };
    assert_eq!(validate_message(&over_presence), Err(ThinWireError::PresenceFull));

    let bad_strip_geometry = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 4,
        height: 4,
        rgb565_bytes: vec![0x00; 30],
    };
    assert!(validate_message(&bad_strip_geometry).is_err());

    let oversized_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0x00; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    assert_eq!(
        validate_message(&oversized_strip),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );
}

#[test]
fn cursor_and_frame_decoder_reject_non_canonical_truncated_trailing_and_oversized()
-> Result<(), Box<dyn Error>> {
    // Non-canonical multi-byte encoding of 0
    let mut non_canon = Cursor::new(&[0x80, 0x00]);
    assert_eq!(non_canon.take_varint(64), Err(ThinWireError::NonCanonical));

    // Truncated continuation byte
    let mut trunc = Cursor::new(&[0x81]);
    assert_eq!(trunc.take_varint(64), Err(ThinWireError::Truncated));

    // 64-bit overflow on 10th byte (> 0x01)
    let mut overflow = Cursor::new(&[0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x02]);
    assert!(matches!(
        overflow.take_varint(64),
        Err(ThinWireError::Invalid(_))
    ));

    // Canonical u64::MAX round-trip
    let mut buf = Vec::new();
    push_varint(u64::MAX, &mut buf);
    let mut c = Cursor::new(&buf);
    assert_eq!(c.take_varint(64)?, u64::MAX);
    assert_eq!(c.remaining(), 0);

    // Pre-allocation > THIN_MAX_FRAME_BYTES rejection
    let oversized = vec![0x00; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    // Trailing bytes rejection on a valid frame
    let frame = ThinFrame {
        sender: [0x44; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        qos: ThinQos::ControlCritical,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
    };
    let mut encoded = encode_thin_frame(&frame)?;
    encoded.push(0x00);
    assert_eq!(decode_thin_frame(&encoded), Err(ThinWireError::Trailing(1)));
    Ok(())
}
