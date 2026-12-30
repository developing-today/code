//! Integration tests for `id_wire` covering canonical golden vector
//! round-trips, frame size and framing error bounds, identifier validation,
//! and low-level `Cursor` / `ThinQos` / `ThinSyncState` invariants.
//!
//! Refs #28004, Refs #27689.

use id_wire::{
    Cursor, SCHEMA_MAJOR, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES,
    THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinSyncState,
    ThinWireError, decode_thin_frame, encode_thin_frame, is_forbidden_id_char, push_varint,
    validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err(String::from("odd hex length"));
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let hi = hex_nibble(chunk[0]).ok_or_else(|| String::from("invalid hex hi nibble"))?;
        let lo = hex_nibble(chunk[1]).ok_or_else(|| String::from("invalid hex lo nibble"))?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[test]
fn canonical_golden_vectors_decode_and_reencode_bit_for_bit() -> Result<(), String> {
    assert_eq!(SCHEMA_MAJOR, 1);

    let vectors = [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ];

    for (name, hex_vec) in vectors {
        let raw = decode_hex(hex_vec)?;
        let frame = decode_thin_frame(&raw)
            .map_err(|err| format!("{name} decode failed: {err}"))?;
        frame
            .message
            .validate()
            .map_err(|err| format!("{name} message validate failed: {err}"))?;
        assert_eq!(frame.message.room_id(), "lobby");

        let reencoded = encode_thin_frame(&frame)
            .map_err(|err| format!("{name} encode failed: {err}"))?;
        assert_eq!(reencoded, raw, "round-trip mismatch for {name}");
    }

    Ok(())
}

#[test]
fn frame_decode_enforces_oversized_truncated_and_trailing_bounds() -> Result<(), String> {
    // Oversized input (> 1024 bytes) fails immediately with Oversized(len).
    let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    // Empty and truncated frames fail with Truncated.
    assert_eq!(decode_thin_frame(&[]), Err(ThinWireError::Truncated));

    let subscribe = decode_hex(THIN_VEC_SUBSCRIBE)?;
    let truncated = &subscribe[..subscribe.len() - 1];
    assert_eq!(decode_thin_frame(truncated), Err(ThinWireError::Truncated));

    // Appending a trailing byte must be rejected with Trailing(1).
    let mut with_trailing = subscribe;
    with_trailing.push(0xFF);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinWireError::Trailing(1))
    );

    Ok(())
}

#[test]
fn identifier_validators_reject_empty_oversized_and_forbidden_chars() {
    assert!(validate_room_id("lobby").is_ok());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&"a".repeat(THIN_MAX_ROOM_ID_BYTES)).is_ok());
    assert!(validate_room_id(&"a".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());
    assert!(validate_room_id("room\u{202E}spoof").is_err());
    assert!(validate_room_id("room\0null").is_err());

    assert!(validate_label("door").is_ok());
    assert!(validate_label("").is_err());
    assert!(validate_label(&"b".repeat(THIN_MAX_LABEL_BYTES)).is_ok());
    assert!(validate_label(&"b".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    assert!(validate_label("label\u{200B}zwsp").is_err());

    assert!(is_forbidden_id_char('\u{00AD}'));
    assert!(is_forbidden_id_char('\u{202E}'));
    assert!(is_forbidden_id_char('\0'));
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));
}

#[test]
fn qos_sync_state_and_cursor_varint_round_trip() -> Result<(), ThinWireError> {
    for raw in 0_u8..=255 {
        if let Some(qos) = ThinQos::from_wire(raw) {
            assert_eq!(qos.wire(), raw);
        }
        if let Some(state) = ThinSyncState::from_wire(raw) {
            assert_eq!(state.wire(), raw);
        }
    }

    let values = [0_u64, 1, 127, 128, 16_384, u64::from(u32::MAX), u64::MAX];
    let mut buf = Vec::new();
    for &v in &values {
        push_varint(v, &mut buf);
    }

    let mut cursor = Cursor::new(&buf);
    for &expected in &values {
        let got = cursor.take_varint(64)?;
        assert_eq!(got, expected);
    }
    assert_eq!(cursor.remaining(), 0);
    assert_eq!(cursor.take_u8(), Err(ThinWireError::Truncated));

    Ok(())
}
