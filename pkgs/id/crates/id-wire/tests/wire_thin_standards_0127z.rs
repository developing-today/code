//! Cross-crate standards and bounds regression suite for `id-wire`
//! (`WireProfile::Thin` postcard-v1 codec; Refs #28004, #27689, #25105).
//!
//! Verifies all four pinned golden vectors, all seven `ThinMessage` variants,
//! `ThinQos` / `ThinSyncState` wire mappings, identifier hygiene checks,
//! canonical LEB128 varint bounds, and frame-level size/trailing/mismatch
//! rejection.

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD,
    THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos, ThinSyncState,
    ThinWireError, decode_thin_frame, decode_thin_message, encode_thin_frame, encode_thin_message,
    is_forbidden_id_char, push_varint, validate_label, validate_room_id,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn decode_hex(s: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if !s.len().is_multiple_of(2) {
        return Err("odd hex length".into());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16).ok_or("invalid hex nibble")?;
        let lo = (pair[1] as char).to_digit(16).ok_or("invalid hex nibble")?;
        let byte = u8::try_from((hi << 4) | lo)?;
        out.push(byte);
    }
    Ok(out)
}

#[test]
fn all_four_pinned_golden_vectors_decode_and_reencode_identically() -> TestResult {
    for (name, hex_vec) in [
        ("THIN_VEC_SUBSCRIBE", THIN_VEC_SUBSCRIBE),
        ("THIN_VEC_CONFIRM", THIN_VEC_CONFIRM),
        ("THIN_VEC_HEAD", THIN_VEC_HEAD),
        ("THIN_VEC_STRIP", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex(hex_vec)?;
        let decoded =
            decode_thin_frame(&raw).map_err(|e| format!("{name} failed to decode: {e}"))?;
        let reencoded =
            encode_thin_frame(&decoded).map_err(|e| format!("{name} failed to re-encode: {e}"))?;
        assert_eq!(
            reencoded, raw,
            "golden vector {name} must roundtrip byte-for-byte"
        );
    }
    Ok(())
}

#[test]
fn all_seven_thin_message_variants_roundtrip_via_frame_and_payload_codecs() -> TestResult {
    let cases = [
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            Some([0xaa; 32]),
            ThinMessage::SubscribeRoom {
                room_id: "lobby".to_owned(),
                resume_token: Some(vec![0xde, 0xad, 0xbe, 0xef]),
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
            Some([0xbb; 32]),
            ThinMessage::SnapshotJoin {
                room_id: "room-42".to_owned(),
                epoch: 3,
                head_seq: 128,
                presence: vec!["alice".to_owned(), "bob".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Stale,
            None,
            ThinMessage::PresenceDelta {
                room_id: "room-42".to_owned(),
                epoch: 3,
                seq: 129,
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
                room_id: "room-42".to_owned(),
                epoch: 4,
                head_seq: 999,
                sync_state: ThinSyncState::OfflineAuthored.wire(),
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            Some([0xcc; 32]),
            ThinMessage::ConfirmAct {
                room_id: "room-42".to_owned(),
                correlation_seq: 77,
                form_id: "confirm-door".to_owned(),
                action_id: "open".to_owned(),
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            None,
            ThinMessage::DisplayStrip {
                room_id: "room-42".to_owned(),
                frame_id: 12,
                strip_index: 0,
                strip_count: 4,
                y_offset: 0,
                width: 16,
                height: 2,
                rgb565_bytes: vec![0x1f; 64],
            },
        ),
    ];

    for (idx, (qos, sync_state, recipient, msg)) in cases.into_iter().enumerate() {
        let mut payload = Vec::new();
        encode_thin_message(&msg, &mut payload);
        let decoded_msg = decode_thin_message(&payload)?;
        assert_eq!(decoded_msg, msg);

        let frame = ThinFrame {
            sender: [0x11; 32],
            recipient,
            stream_id: 1,
            sequence: u64::try_from(idx + 1)?,
            timestamp_ms: 1_800_000_000_000 + u64::try_from(idx)?,
            qos,
            sync_state,
            message: msg,
        };
        let wire = encode_thin_frame(&frame)?;
        assert!(wire.len() <= THIN_MAX_FRAME_BYTES);
        let decoded_frame = decode_thin_frame(&wire)?;
        assert_eq!(decoded_frame, frame);
    }
    Ok(())
}

#[test]
fn qos_and_sync_state_wire_mappings_reject_bulk_backfill_and_out_of_range() {
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    // BulkBackfill (3) is explicitly forbidden on WireProfile::Thin.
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
fn identifier_hygiene_rejects_control_bidi_zwj_whitespace_and_oversized_names() {
    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\u{200d}'));
    assert!(is_forbidden_id_char('\u{feff}'));
    assert!(!is_forbidden_id_char('a'));

    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    let over_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    assert!(validate_room_id(&max_room).is_ok());
    assert!(validate_room_id(&over_room).is_err());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id("room with space").is_err());
    assert!(validate_room_id("room\u{202e}spoof").is_err());

    let max_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    let over_label = "l".repeat(THIN_MAX_LABEL_BYTES + 1);
    assert!(validate_label(&max_label).is_ok());
    assert!(validate_label(&over_label).is_err());
    assert!(validate_label("").is_err());
    assert!(validate_label("bad\nlabel").is_err());
    assert!(validate_label("bad\u{200b}zwsp").is_err());
}

#[test]
fn cursor_varint_rejects_non_canonical_trailing_zero_overflow_and_truncation() -> TestResult {
    for val in [
        0_u64,
        1,
        127,
        128,
        16_383,
        16_384,
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        let mut buf = Vec::new();
        push_varint(val, &mut buf);
        let mut c = Cursor::new(&buf);
        assert_eq!(c.take_varint(64)?, val);
        assert_eq!(c.remaining(), 0);
    }

    // Non-canonical zero: [0x80, 0x00]
    let mut non_canon = Cursor::new(&[0x80, 0x00]);
    assert_eq!(non_canon.take_varint(64), Err(ThinWireError::NonCanonical));

    // Truncated multi-byte varint
    let mut trunc = Cursor::new(&[0x81]);
    assert_eq!(trunc.take_varint(64), Err(ThinWireError::Truncated));

    // Overflow of 16-bit field width (65536 = 0x80, 0x80, 0x04)
    let mut wide_buf = Vec::new();
    push_varint(65_536, &mut wide_buf);
    let mut width_cur = Cursor::new(&wide_buf);
    assert!(matches!(
        width_cur.take_varint(16),
        Err(ThinWireError::Invalid(_))
    ));
    Ok(())
}

#[test]
fn frame_decoder_rejects_oversized_trailing_sync_mismatch_and_display_strip_bounds() -> TestResult {
    // Oversized raw frame (> 1024 B)
    let too_big = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&too_big),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    // Trailing byte appended to a valid golden frame
    let mut trailing = decode_hex(THIN_VEC_HEAD)?;
    trailing.push(0x00);
    assert_eq!(
        decode_thin_frame(&trailing),
        Err(ThinWireError::Trailing(1))
    );

    // Presence list exceeding THIN_MAX_PRESENCE_ITEMS (32)
    let too_many_peers: Vec<String> = (0..=THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("p{i}"))
        .collect();
    let bad_snapshot = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: too_many_peers,
        resume_token: vec![1],
    };
    assert_eq!(bad_snapshot.validate(), Err(ThinWireError::PresenceFull));

    // DisplayStrip exceeding THIN_MAX_DISPLAY_STRIP_BYTES (768)
    let bad_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0_u8; THIN_MAX_DISPLAY_STRIP_BYTES + 32],
    };
    assert!(matches!(
        bad_strip.validate(),
        Err(ThinWireError::Oversized(_))
    ));

    // SyncState mismatch between frame TLV and JournalHead payload
    let mismatched = ThinFrame {
        sender: [0x22; 32],
        recipient: None,
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 100,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 1,
            head_seq: 5,
            sync_state: ThinSyncState::Stale.wire(),
        },
    };
    let wire_mismatch = encode_thin_frame(&mismatched)?;
    assert_eq!(
        decode_thin_frame(&wire_mismatch),
        Err(ThinWireError::Invalid("sync_state mismatch"))
    );
    Ok(())
}
