//! Cross-platform `#![no_std]` thin wire codec parity integration tests for
//! `id_wire` covering all four pinned cross-crate golden vectors, full
//! `ThinMessage` variant round-trips, varint/TLV canonical checks, and
//! identifier hygiene guards.
//!
//! Refs #27689, Refs #28004.

use id_wire::{
    Cursor, SCHEMA_MAJOR, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError, decode_thin_frame,
    encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks_exact(2)
        .filter_map(|pair| {
            let s = core::str::from_utf8(pair).ok()?;
            u8::from_str_radix(s, 16).ok()
        })
        .collect()
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_identically() -> Result<(), ThinWireError> {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(THIN_MAX_PRESENCE_ITEMS, 32);

    for vec_hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(vec_hex);
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);
        let decoded = decode_thin_frame(&raw)?;
        let reencoded = encode_thin_frame(&decoded)?;
        assert_eq!(reencoded, raw);
    }
    Ok(())
}

#[test]
fn snapshot_join_and_presence_delta_roundtrip_with_recipient_and_sync_state()
-> Result<(), ThinWireError> {
    let snap = ThinFrame {
        sender: [0x12; 32],
        recipient: Some([0x34; 32]),
        stream_id: 3,
        sequence: 10,
        timestamp_ms: 1_735_000_000_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SnapshotJoin {
            room_id: "core-room".to_owned(),
            epoch: 2,
            head_seq: 99,
            presence: vec!["alice".to_owned(), "bob".to_owned()],
            resume_token: vec![0xDE, 0xAD, 0xBE, 0xEF],
        },
    };
    let snap_bytes = encode_thin_frame(&snap)?;
    assert_eq!(decode_thin_frame(&snap_bytes)?, snap);

    let delta = ThinFrame {
        sender: [0x12; 32],
        recipient: None,
        stream_id: 3,
        sequence: 11,
        timestamp_ms: 1_735_000_001_000,
        qos: ThinQos::PresenceBestEffort,
        sync_state: ThinSyncState::Stale,
        message: ThinMessage::PresenceDelta {
            room_id: "core-room".to_owned(),
            epoch: 2,
            seq: 100,
            joined: vec!["carol".to_owned()],
            left: vec!["bob".to_owned()],
            sync_state: ThinSyncState::Stale.wire(),
        },
    };
    let delta_bytes = encode_thin_frame(&delta)?;
    assert_eq!(decode_thin_frame(&delta_bytes)?, delta);
    Ok(())
}

#[test]
fn rejects_oversized_noncanonical_bulk_qos_and_forbidden_identifiers() {
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinSyncState::from_wire(3), None);
    assert_eq!(
        decode_thin_frame(&vec![0_u8; THIN_MAX_FRAME_BYTES + 1]),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );
    assert_eq!(decode_thin_frame(&[]), Err(ThinWireError::Truncated));

    let mut overlong = Cursor::new(&[0x80_u8, 0x00]);
    assert_eq!(overlong.take_varint(64), Err(ThinWireError::NonCanonical));

    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\u{200b}'));
    assert!(validate_room_id("room with space").is_err());
    assert!(validate_room_id("room\u{202e}spoof").is_err());
    assert!(validate_label("   ").is_err());
    assert!(validate_label("Grace Hopper").is_ok());

    let bad_strip = ThinMessage::DisplayStrip {
        room_id: "core-room".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 4,
        height: 4,
        rgb565_bytes: vec![0_u8; 10],
    };
    assert!(bad_strip.validate().is_err());
}
