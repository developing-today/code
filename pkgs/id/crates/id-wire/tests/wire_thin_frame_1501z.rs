//! Integration contract tests for `id_wire` (`WireProfile::Thin`).
//!
//! Covers `ThinQos` and `ThinSyncState` wire mappings, identifier hygiene
//! (`validate_room_id`, `validate_label`, `is_forbidden_id_char`), round-trip
//! `ThinFrame` encoding/decoding for all 7 `ThinMessage` variants, MCU-class
//! payload bounds (`PresenceFull`, `Oversized`, `Truncated`, `Trailing`), and
//! byte-for-byte pinned golden hex vectors.

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD,
    THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos, ThinSyncState,
    ThinWireError, decode_thin_frame, encode_thin_frame, is_forbidden_id_char, validate_label,
    validate_room_id,
};

fn hex_decode(hex: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = hex.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err("odd hex length");
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            b'A'..=b'F' => pair[0] - b'A' + 10,
            _ => return Err("invalid hex nibble"),
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            b'A'..=b'F' => pair[1] - b'A' + 10,
            _ => return Err("invalid hex nibble"),
        };
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

#[test]
fn qos_and_sync_state_wire_discriminants_reject_out_of_range_bytes() {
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
fn room_id_and_label_hygiene_enforces_exact_bounds_and_forbidden_chars() {
    for ch in [
        '\0', '\n', '\u{00ad}', '\u{200b}', '\u{200d}', '\u{202e}', '\u{feff}',
    ] {
        assert!(is_forbidden_id_char(ch));
    }
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));

    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    let over_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    assert_eq!(validate_room_id(&max_room), Ok(()));
    assert!(matches!(
        validate_room_id(""),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id(&over_room),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id("room with space"),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id("room\u{202e}spoof"),
        Err(ThinWireError::Invalid(_))
    ));

    let max_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    let over_label = "l".repeat(THIN_MAX_LABEL_BYTES + 1);
    assert_eq!(validate_label(&max_label), Ok(()));
    assert_eq!(validate_label("Ada Lovelace"), Ok(()));
    assert!(matches!(validate_label(""), Err(ThinWireError::Invalid(_))));
    assert!(matches!(
        validate_label("   "),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_label(&over_label),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_label("alice\u{200d}"),
        Err(ThinWireError::Invalid(_))
    ));
}

#[test]
fn all_seven_thin_message_variants_roundtrip_inside_thin_frame() -> Result<(), ThinWireError> {
    let cases = [
        (
            None,
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            ThinMessage::SubscribeRoom {
                room_id: "lobby".to_owned(),
                resume_token: Some(vec![0xAA, 0xBB, 0xCC]),
            },
        ),
        (
            Some([0x33; 32]),
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            ThinMessage::UnsubscribeRoom {
                room_id: "lobby".to_owned(),
            },
        ),
        (
            None,
            ThinQos::StateReliable,
            ThinSyncState::Live,
            ThinMessage::SnapshotJoin {
                room_id: "workshop".to_owned(),
                epoch: 3,
                head_seq: 42,
                presence: vec!["ada".to_owned(), "grace".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
        ),
        (
            None,
            ThinQos::PresenceBestEffort,
            ThinSyncState::Stale,
            ThinMessage::PresenceDelta {
                room_id: "workshop".to_owned(),
                epoch: 3,
                seq: 43,
                joined: vec!["linus".to_owned()],
                left: vec!["ada".to_owned()],
                sync_state: ThinSyncState::Stale.wire(),
            },
        ),
        (
            None,
            ThinQos::StateReliable,
            ThinSyncState::Live,
            ThinMessage::JournalHead {
                room_id: "workshop".to_owned(),
                epoch: 3,
                head_seq: 44,
                sync_state: ThinSyncState::Live.wire(),
            },
        ),
        (
            Some([0x44; 32]),
            ThinQos::ControlCritical,
            ThinSyncState::OfflineAuthored,
            ThinMessage::ConfirmAct {
                room_id: "workshop".to_owned(),
                correlation_seq: 9,
                form_id: "door".to_owned(),
                action_id: "unlock".to_owned(),
            },
        ),
        (
            None,
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            ThinMessage::DisplayStrip {
                room_id: "workshop".to_owned(),
                frame_id: 7,
                strip_index: 0,
                strip_count: 2,
                y_offset: 0,
                width: 8,
                height: 2,
                rgb565_bytes: vec![0xF8; 32],
            },
        ),
    ];

    for (seq, (recipient, qos, sync_state, message)) in cases.into_iter().enumerate() {
        let frame = ThinFrame {
            sender: [0x11; 32],
            recipient,
            stream_id: 1,
            sequence: u64::try_from(seq + 1).unwrap_or(1),
            timestamp_ms: 1_760_000_000_000 + u64::try_from(seq).unwrap_or(0),
            qos,
            sync_state,
            message,
        };
        let encoded = encode_thin_frame(&frame)?;
        let decoded = decode_thin_frame(&encoded)?;
        assert_eq!(decoded, frame);
    }
    Ok(())
}

#[test]
fn mcu_payload_bounds_and_wire_framing_errors_are_enforced() -> Result<(), ThinWireError> {
    let too_many: Vec<String> = (0..=THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("user-{i}"))
        .collect();
    let presence_msg = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: too_many,
        resume_token: Vec::new(),
    };
    assert_eq!(presence_msg.validate(), Err(ThinWireError::PresenceFull));

    let oversized_token = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0x55; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert!(matches!(
        oversized_token.validate(),
        Err(ThinWireError::Invalid(_))
    ));

    let oversized_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    assert_eq!(
        oversized_strip.validate(),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );

    let bad_strip_index = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 2,
        strip_count: 2,
        y_offset: 0,
        width: 2,
        height: 2,
        rgb565_bytes: vec![0; 8],
    };
    assert!(matches!(
        bad_strip_index.validate(),
        Err(ThinWireError::Invalid(_))
    ));

    let valid_frame = ThinFrame {
        sender: [0x22; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_760_000_000_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
    };
    let mut encoded = encode_thin_frame(&valid_frame)?;
    assert_eq!(
        decode_thin_frame(&encoded[..encoded.len() - 1]),
        Err(ThinWireError::Truncated)
    );
    encoded.push(0xFF);
    assert_eq!(decode_thin_frame(&encoded), Err(ThinWireError::Trailing(1)));
    Ok(())
}

#[test]
fn pinned_cross_crate_golden_vectors_decode_and_reencode_byte_for_byte()
-> Result<(), Box<dyn std::error::Error>> {
    for hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = hex_decode(hex)?;
        let decoded = decode_thin_frame(&raw)?;
        let reencoded = encode_thin_frame(&decoded)?;
        assert_eq!(reencoded, raw);
    }
    Ok(())
}
