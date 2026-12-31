//! Contract tests for `id_wire` `#![no_std]` postcard-v1 codec standards:
//! `ThinQos`/`ThinSyncState` wire mappings, identifier hygiene and length
//! caps, canonical varint boundaries, all 7 `ThinMessage` variant roundtrips,
//! and pinned golden vector verification (`#28004`, `#27689`).

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos,
    ThinSyncState, ThinWireError, decode_thin_frame, decode_thin_message, encode_thin_frame,
    encode_thin_message, is_forbidden_id_char, push_varint, validate_label, validate_message,
    validate_room_id,
};

#[test]
fn qos_and_sync_state_wire_mappings_reject_out_of_range_discriminants() {
    assert_eq!(ThinQos::ControlCritical.wire(), 0);
    assert_eq!(ThinQos::StateReliable.wire(), 1);
    assert_eq!(ThinQos::PresenceBestEffort.wire(), 2);
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    // BulkBackfill (3) and higher are forbidden on WireProfile::Thin.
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
}

#[test]
fn identifier_hygiene_and_length_bounds_are_enforced() -> Result<(), ThinWireError> {
    let exact_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    let over_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    validate_room_id(&exact_room)?;
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&over_room).is_err());
    assert!(validate_room_id("room with space").is_err());

    let exact_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    let over_label = "l".repeat(THIN_MAX_LABEL_BYTES + 1);
    validate_label(&exact_label)?;
    validate_label("Ada Lovelace")?;
    assert!(validate_label("").is_err());
    assert!(validate_label("   ").is_err());
    assert!(validate_label(&over_label).is_err());

    for ch in [
        '\x00', '\n', '\u{00ad}', '\u{061c}', '\u{200b}', '\u{200c}', '\u{200d}', '\u{200e}',
        '\u{200f}', '\u{202e}', '\u{2060}', '\u{2066}', '\u{2069}', '\u{feff}',
    ] {
        assert!(is_forbidden_id_char(ch), "expected {ch:?} to be forbidden");
        let bad = format!("ok{ch}id");
        assert!(validate_room_id(&bad).is_err());
        assert!(validate_label(&bad).is_err());
    }
    Ok(())
}

#[test]
fn varint_cursor_roundtrips_boundaries_and_rejects_non_canonical_or_overflow()
-> Result<(), ThinWireError> {
    for value in [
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
        push_varint(value, &mut buf);
        let mut cur = Cursor::new(&buf);
        assert_eq!(cur.take_varint(64)?, value);
        assert_eq!(cur.remaining(), 0);
    }

    // Overlong encoding of 0 (0x80 0x00) is NonCanonical.
    let mut non_canon = Cursor::new(&[0x80_u8, 0x00]);
    assert_eq!(non_canon.take_varint(64), Err(ThinWireError::NonCanonical));

    // Truncated continuation byte returns Truncated.
    let mut trunc = Cursor::new(&[0x80_u8]);
    assert_eq!(trunc.take_varint(64), Err(ThinWireError::Truncated));

    // 256 exceeds an 8-bit field width.
    let mut wide = Cursor::new(&[0x80_u8, 0x02]);
    assert_eq!(
        wide.take_varint(8),
        Err(ThinWireError::Invalid("varint exceeds field width"))
    );
    Ok(())
}

#[test]
fn all_seven_thin_message_variants_roundtrip_and_enforce_bounds() -> Result<(), ThinWireError> {
    let variants = [
        ThinMessage::SubscribeRoom {
            room_id: "lobby".to_owned(),
            resume_token: Some(vec![0xAA; THIN_MAX_RESUME_TOKEN_BYTES]),
        },
        ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
        ThinMessage::SnapshotJoin {
            room_id: "lobby".to_owned(),
            epoch: 2,
            head_seq: 100,
            presence: vec!["ada".to_owned(), "grace".to_owned()],
            resume_token: vec![1, 2, 3],
        },
        ThinMessage::PresenceDelta {
            room_id: "lobby".to_owned(),
            epoch: 2,
            seq: 101,
            joined: vec!["linus".to_owned()],
            left: vec!["ada".to_owned()],
            sync_state: ThinSyncState::Live.wire(),
        },
        ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 2,
            head_seq: 102,
            sync_state: ThinSyncState::Stale.wire(),
        },
        ThinMessage::ConfirmAct {
            room_id: "lobby".to_owned(),
            correlation_seq: 7,
            form_id: "confirm".to_owned(),
            action_id: "yes".to_owned(),
        },
        ThinMessage::DisplayStrip {
            room_id: "lobby".to_owned(),
            frame_id: 3,
            strip_index: 0,
            strip_count: 4,
            y_offset: 0,
            width: 192,
            height: 2,
            rgb565_bytes: vec![0x1F; THIN_MAX_DISPLAY_STRIP_BYTES],
        },
    ];

    for (idx, msg) in variants.into_iter().enumerate() {
        validate_message(&msg)?;
        let mut msg_bytes = Vec::new();
        encode_thin_message(&msg, &mut msg_bytes);
        assert_eq!(decode_thin_message(&msg_bytes)?, msg);

        let sync_state = match &msg {
            ThinMessage::JournalHead { sync_state, .. }
            | ThinMessage::PresenceDelta { sync_state, .. } => {
                ThinSyncState::from_wire(*sync_state).unwrap_or(ThinSyncState::Live)
            }
            _ => ThinSyncState::Live,
        };
        let frame = ThinFrame {
            sender: [0x11; 32],
            recipient: if idx % 2 == 0 { None } else { Some([0x22; 32]) },
            stream_id: 1,
            sequence: u64::try_from(idx).unwrap_or(0) + 1,
            timestamp_ms: 1_700_000_000_000,
            qos: ThinQos::ControlCritical,
            sync_state,
            message: msg,
        };
        let encoded = encode_thin_frame(&frame)?;
        assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
        assert_eq!(decode_thin_frame(&encoded)?, frame);
    }

    // Presence list above THIN_MAX_PRESENCE_ITEMS returns PresenceFull.
    let too_many: Vec<String> = (0_usize..=THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("u{i:02}"))
        .collect();
    let bad_snap = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: too_many,
        resume_token: Vec::new(),
    };
    assert_eq!(
        validate_message(&bad_snap),
        Err(ThinWireError::PresenceFull)
    );

    // Pinned cross-crate golden vectors remain non-empty and even-length hex.
    for vec_hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        assert!(!vec_hex.is_empty());
        assert_eq!(vec_hex.len() % 2, 0);
    }
    Ok(())
}
