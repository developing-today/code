//! Golden vector round-trips, identifier hygiene, MCU payload limits,
//! and cursor canonicality contract tests for `id-wire` (Refs #27689).
//!
//! ABI drift-audit scope (Run 219, 2026-12-31T08:32:16Z):
//! Pure Rust integration test suite covering `id-wire` golden vectors, identifier
//! hygiene, MCU payload bounds, and cursor canonicality; defines no `extern "C"`
//! FFI exports, host shims, or Roc platform bindings. Audited against
//! `pkgs/id/examples/roc-world/ABI.md`, `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, `pkgs/id/examples/roc-web-wasm/platform.roc`,
//! and `pkgs/id/examples/roc-stdio/platform.roc`: zero ABI drift observed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinMessage, ThinQos, ThinSyncState, ThinWireError, decode_thin_frame, encode_thin_frame,
    is_forbidden_id_char, push_varint, validate_label, validate_message, validate_room_id,
};

fn decode_hex(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16).unwrap();
        let lo = (pair[1] as char).to_digit(16).unwrap();
        out.push(((hi << 4) | lo) as u8);
    }
    out
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_byte_for_byte() {
    for hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(hex);
        let frame = decode_thin_frame(&raw).unwrap();
        let reencoded = encode_thin_frame(&frame).unwrap();
        assert_eq!(reencoded, raw);
        assert!(frame.message.validate().is_ok());
    }
}

#[test]
fn qos_and_sync_state_wire_discriminants_reject_out_of_range_values() {
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None); // BulkBackfill forbidden on Thin
    assert_eq!(ThinQos::from_wire(u8::MAX), None);

    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
}

#[test]
fn identifier_hygiene_and_mcu_payload_bounds_are_enforced() {
    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\u{202E}')); // BiDi override
    assert!(is_forbidden_id_char('\u{200B}')); // ZWSP
    assert!(is_forbidden_id_char('\u{FEFF}')); // BOM
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));

    assert!(validate_room_id("lobby-1").is_ok());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());
    assert!(validate_room_id("bad\u{202E}room").is_err());

    assert!(validate_label("open").is_ok());
    assert!(validate_label("").is_err());
    assert!(validate_label(&"x".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());

    let too_many_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 2,
        presence: (0..=THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i}"))
            .collect(),
        resume_token: vec![1, 2],
    };
    assert_eq!(
        validate_message(&too_many_presence),
        Err(ThinWireError::PresenceFull)
    );

    let oversized_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    assert!(matches!(
        validate_message(&oversized_strip),
        Err(ThinWireError::Oversized(_))
    ));
}

#[test]
fn cursor_varint_roundtrip_and_non_canonical_or_truncated_rejection() {
    let mut encoded = Vec::new();
    for v in [
        0u64,
        1,
        127,
        128,
        16_383,
        16_384,
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        encoded.clear();
        push_varint(v, &mut encoded);
        let mut cursor = Cursor::new(&encoded);
        assert_eq!(cursor.take_varint(64).unwrap(), v);
        assert_eq!(cursor.remaining(), 0);
    }

    // Overlong varint for 0 (`0x80, 0x00`) must be rejected as non-canonical.
    let mut overlong = Cursor::new(&[0x80, 0x00]);
    assert_eq!(overlong.take_varint(64), Err(ThinWireError::NonCanonical));

    // Unterminated continuation byte must be rejected as truncated.
    let mut truncated = Cursor::new(&[0x81]);
    assert_eq!(truncated.take_varint(64), Err(ThinWireError::Truncated));

    // Trailing bytes on a valid frame must be rejected as Trailing.
    let mut with_trailing = decode_hex(THIN_VEC_HEAD);
    with_trailing.push(0xFF);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinWireError::Trailing(1))
    );
}
