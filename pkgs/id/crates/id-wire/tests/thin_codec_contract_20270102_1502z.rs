//! Contract tests for `id_wire` thin postcard-v1 codec (#27689, #28004).

use id_wire::{
    THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP,
    THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = nibble(pair[0]);
        let lo = nibble(pair[1]);
        out.push((hi << 4) | lo);
    }
    out
}

const fn nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

#[test]
fn qos_and_sync_state_wire_discriminants_enforce_thin_profile_bounds() {
    for qos in [
        ThinQos::ControlCritical,
        ThinQos::StateReliable,
        ThinQos::PresenceBestEffort,
    ] {
        assert_eq!(ThinQos::from_wire(qos.wire()), Some(qos));
    }
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::from_wire(u8::MAX), None);

    for state in [
        ThinSyncState::Live,
        ThinSyncState::Stale,
        ThinSyncState::OfflineAuthored,
    ] {
        assert_eq!(ThinSyncState::from_wire(state.wire()), Some(state));
    }
    assert_eq!(ThinSyncState::from_wire(3), None);
    assert_eq!(ThinSyncState::from_wire(u8::MAX), None);
}

#[test]
fn identifier_hygiene_rejects_control_bidi_zw_and_length_overflow() {
    for ch in [
        '\0', '\n', '\u{00ad}', '\u{200b}', '\u{202e}', '\u{2066}', '\u{feff}',
    ] {
        assert!(is_forbidden_id_char(ch));
    }
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));

    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    assert_eq!(validate_room_id(&max_room), Ok(()));
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());
    assert!(validate_room_id("room with space").is_err());
    assert!(validate_room_id("room\u{202e}spoof").is_err());

    let max_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    assert_eq!(validate_label(&max_label), Ok(()));
    assert_eq!(validate_label("Alice Smith"), Ok(()));
    assert!(validate_label("").is_err());
    assert!(validate_label("   ").is_err());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    assert!(validate_label("alice\u{200b}bob").is_err());
}

#[test]
fn pinned_golden_vectors_round_trip_byte_for_byte() {
    for hex_vec in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(hex_vec);
        let decoded = decode_thin_frame(&raw);
        assert!(decoded.is_ok());
        if let Ok(frame) = decoded {
            assert_eq!(frame.message.room_id(), "lobby");
            assert_eq!(frame.message.validate(), Ok(()));
            let reencoded = encode_thin_frame(&frame);
            assert_eq!(reencoded, Ok(raw));
        }
    }
}

#[test]
fn thin_frame_round_trip_and_truncation_trailing_error_checks() {
    let frames = [
        ThinFrame {
            sender: [0x11; 32],
            recipient: None,
            stream_id: 1,
            sequence: 7,
            timestamp_ms: 1_700_000_000_000,
            qos: ThinQos::ControlCritical,
            sync_state: ThinSyncState::Live,
            message: ThinMessage::UnsubscribeRoom {
                room_id: "lobby".to_owned(),
            },
        },
        ThinFrame {
            sender: [0x22; 32],
            recipient: Some([0x33; 32]),
            stream_id: 2,
            sequence: 8,
            timestamp_ms: 1_700_000_000_500,
            qos: ThinQos::StateReliable,
            sync_state: ThinSyncState::Stale,
            message: ThinMessage::SnapshotJoin {
                room_id: "studio-1".to_owned(),
                epoch: 3,
                head_seq: 42,
                presence: vec!["alice".to_owned(), "bob".to_owned()],
                resume_token: vec![0xde, 0xad, 0xbe, 0xef],
            },
        },
        ThinFrame {
            sender: [0x44; 32],
            recipient: None,
            stream_id: 3,
            sequence: 9,
            timestamp_ms: 1_700_000_001_000,
            qos: ThinQos::PresenceBestEffort,
            sync_state: ThinSyncState::OfflineAuthored,
            message: ThinMessage::PresenceDelta {
                room_id: "studio-1".to_owned(),
                epoch: 3,
                seq: 43,
                joined: vec!["carol".to_owned()],
                left: vec!["bob".to_owned()],
                sync_state: ThinSyncState::OfflineAuthored.wire(),
            },
        },
    ];

    for frame in frames {
        let encoded = encode_thin_frame(&frame);
        assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            assert_eq!(decode_thin_frame(&bytes), Ok(frame));

            let truncated = &bytes[..bytes.len() - 1];
            assert_eq!(decode_thin_frame(truncated), Err(ThinWireError::Truncated));

            let mut with_trailing = bytes.clone();
            with_trailing.push(0x00);
            assert_eq!(
                decode_thin_frame(&with_trailing),
                Err(ThinWireError::Trailing(1))
            );
        }
    }
}
