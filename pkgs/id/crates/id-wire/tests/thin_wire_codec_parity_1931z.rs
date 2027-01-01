//! Cross-platform parity and boundary integration tests for the `#![no_std]`
//! `id-wire` `WireProfile::Thin` postcard-v1 codec.
//!
//! Refs #28004, #27689.

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos,
    ThinSyncState, ThinWireError, decode_thin_frame, encode_thin_frame, encode_thin_frame_ref,
    is_forbidden_id_char, validate_label, validate_message, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex byte: {b}")),
    }
}

#[test]
fn wire_enums_enforce_closed_discriminant_sets() {
    assert_eq!(ThinQos::ControlCritical.wire(), 0);
    assert_eq!(ThinQos::StateReliable.wire(), 1);
    assert_eq!(ThinQos::PresenceBestEffort.wire(), 2);
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::from_wire(255), None);

    assert_eq!(ThinSyncState::Live.wire(), 0);
    assert_eq!(ThinSyncState::Stale.wire(), 1);
    assert_eq!(ThinSyncState::OfflineAuthored.wire(), 2);
    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
    assert_eq!(ThinSyncState::from_wire(255), None);
}

#[test]
fn identifier_and_label_hygiene_rejects_control_bidi_and_oversize() {
    for ch in [
        '\0', '\n', '\u{00ad}', '\u{200b}', '\u{202e}', '\u{2066}', '\u{feff}',
    ] {
        assert!(is_forbidden_id_char(ch), "expected forbidden char {ch:?}");
    }
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));

    assert!(validate_room_id("").is_err());
    assert!(validate_room_id("room with space").is_err());
    assert!(validate_room_id("room\u{202e}id").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES)).is_ok());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());

    assert!(validate_label("").is_err());
    assert!(validate_label("   ").is_err());
    assert!(validate_label("alice\x07").is_err());
    assert!(validate_label("Alice B").is_ok());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES)).is_ok());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
}

#[test]
fn all_seven_thin_message_variants_roundtrip_through_frame_codec() -> Result<(), ThinWireError> {
    let cases = [
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            None,
            ThinMessage::SubscribeRoom {
                room_id: "lobby".to_owned(),
                resume_token: None,
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            Some([0x33; 32]),
            ThinMessage::SubscribeRoom {
                room_id: "lobby".to_owned(),
                resume_token: Some(vec![0xDE, 0xAD, 0xBE, 0xEF]),
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            None,
            ThinMessage::UnsubscribeRoom {
                room_id: "lobby".to_owned(),
            },
        ),
        (
            ThinQos::StateReliable,
            ThinSyncState::Live,
            Some([0x44; 32]),
            ThinMessage::SnapshotJoin {
                room_id: "studio".to_owned(),
                epoch: 3,
                head_seq: 99,
                presence: vec!["alice".to_owned(), "bob".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Stale,
            None,
            ThinMessage::PresenceDelta {
                room_id: "studio".to_owned(),
                epoch: 3,
                seq: 100,
                joined: vec!["carol".to_owned()],
                left: vec!["bob".to_owned()],
                sync_state: ThinSyncState::Stale.wire(),
            },
        ),
        (
            ThinQos::StateReliable,
            ThinSyncState::OfflineAuthored,
            None,
            ThinMessage::JournalHead {
                room_id: "studio".to_owned(),
                epoch: 3,
                head_seq: 105,
                sync_state: ThinSyncState::OfflineAuthored.wire(),
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            None,
            ThinMessage::ConfirmAct {
                room_id: "studio".to_owned(),
                correlation_seq: 7,
                form_id: "gate".to_owned(),
                action_id: "approve".to_owned(),
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Stale,
            None,
            ThinMessage::DisplayStrip {
                room_id: "studio".to_owned(),
                frame_id: 12,
                strip_index: 1,
                strip_count: 4,
                y_offset: 8,
                width: 4,
                height: 2,
                rgb565_bytes: vec![
                    0xF8, 0x00, 0x07, 0xE0, 0x00, 0x1F, 0xFF, 0xFF, 0, 0, 1, 2, 3, 4, 5, 6,
                ],
            },
        ),
    ];

    for (idx, (qos, sync_state, recipient, message)) in cases.into_iter().enumerate() {
        let frame = ThinFrame {
            sender: [0x11; 32],
            recipient,
            stream_id: 1,
            sequence: (idx as u64) + 1,
            timestamp_ms: 1_700_000_000_000 + (idx as u64),
            qos,
            sync_state,
            message,
        };
        let encoded = encode_thin_frame(&frame)?;
        let encoded_ref = encode_thin_frame_ref(
            frame.sender,
            frame.recipient,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            frame.qos,
            frame.sync_state,
            &frame.message,
        )?;
        assert_eq!(encoded, encoded_ref);
        assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
        let decoded = decode_thin_frame(&encoded)?;
        assert_eq!(decoded, frame);
    }
    Ok(())
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_canonically() -> Result<(), String> {
    for (name, hex_str) in [
        ("THIN_VEC_SUBSCRIBE", THIN_VEC_SUBSCRIBE),
        ("THIN_VEC_CONFIRM", THIN_VEC_CONFIRM),
        ("THIN_VEC_HEAD", THIN_VEC_HEAD),
        ("THIN_VEC_STRIP", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex(hex_str)?;
        let frame = decode_thin_frame(&raw).map_err(|err| format!("{name} decode: {err}"))?;
        let reencoded =
            encode_thin_frame(&frame).map_err(|err| format!("{name} reencode: {err}"))?;
        assert_eq!(reencoded, raw, "golden vector {name} drifted");
    }
    Ok(())
}

#[test]
fn decoder_rejects_oversized_truncated_and_trailing_frames() -> Result<(), String> {
    let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    let golden = decode_hex(THIN_VEC_SUBSCRIBE)?;
    let truncated = &golden[..golden.len() - 1];
    assert_eq!(decode_thin_frame(truncated), Err(ThinWireError::Truncated));

    let mut trailing = golden;
    trailing.push(0x00);
    assert_eq!(
        decode_thin_frame(&trailing),
        Err(ThinWireError::Trailing(1))
    );
    Ok(())
}

#[test]
fn validate_message_enforces_mcu_bounds_and_strip_geometry() {
    let too_many_presence: Vec<String> = (0..=THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("u{i}"))
        .collect();
    assert_eq!(
        validate_message(&ThinMessage::SnapshotJoin {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 1,
            presence: too_many_presence,
            resume_token: vec![1],
        }),
        Err(ThinWireError::PresenceFull)
    );

    let half_plus: Vec<String> = (0..=THIN_MAX_PRESENCE_ITEMS / 2)
        .map(|i| format!("p{i}"))
        .collect();
    assert_eq!(
        validate_message(&ThinMessage::PresenceDelta {
            room_id: "lobby".to_owned(),
            epoch: 1,
            seq: 2,
            joined: half_plus.clone(),
            left: half_plus,
            sync_state: ThinSyncState::Live.wire(),
        }),
        Err(ThinWireError::PresenceFull)
    );

    assert!(
        validate_message(&ThinMessage::SubscribeRoom {
            room_id: "lobby".to_owned(),
            resume_token: Some(vec![0u8; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
        })
        .is_err()
    );

    assert!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 1,
            strip_index: 2,
            strip_count: 2,
            y_offset: 0,
            width: 2,
            height: 2,
            rgb565_bytes: vec![0u8; 8],
        })
        .is_err()
    );

    assert_eq!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 20,
            height: 20,
            rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
        }),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );

    assert!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 4,
            height: 4,
            rgb565_bytes: vec![0u8; 8],
        })
        .is_err()
    );
}

#[test]
fn decoder_rejects_sync_state_mismatch_between_header_and_payload() -> Result<(), ThinWireError> {
    let mismatched = ThinFrame {
        sender: [0x22; 32],
        recipient: None,
        stream_id: 1,
        sequence: 9,
        timestamp_ms: 1_700_000_000_100,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 2,
            head_seq: 42,
            sync_state: ThinSyncState::Stale.wire(),
        },
    };
    let wire = encode_thin_frame(&mismatched)?;
    assert_eq!(
        decode_thin_frame(&wire),
        Err(ThinWireError::Invalid("sync_state mismatch"))
    );
    Ok(())
}

#[test]
fn encode_rejects_frame_exceeding_1024_byte_cap() {
    let big_presence: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("member-{i:02}-{}", "x".repeat(30)))
        .collect();
    let frame = ThinFrame {
        sender: [0x55; 32],
        recipient: Some([0x66; 32]),
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SnapshotJoin {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 1,
            presence: big_presence,
            resume_token: vec![0xAA; THIN_MAX_RESUME_TOKEN_BYTES],
        },
    };
    assert!(matches!(
        encode_thin_frame(&frame),
        Err(ThinWireError::Oversized(len)) if len > THIN_MAX_FRAME_BYTES
    ));
}
