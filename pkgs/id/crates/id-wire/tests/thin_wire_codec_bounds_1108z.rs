//! Integration contract tests for `id-wire` thin wire profile bounds,
//! varint cursor encoding/decoding, identifier validation, and canonical
//! golden vector round-trips (`Refs #28004`, `Refs #27689`).

use id_wire::{
    Cursor, ESP32_MAX_FRAME_RAM_STRIP_BYTES, FRAME_KIND_DIRECT, SCHEMA_MAJOR,
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_EXTENSIONS, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES,
    THIN_MAX_TLV_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinQos, ThinSyncState, WIRE_PROFILE_THIN, decode_thin_frame, encode_thin_frame,
    is_forbidden_id_char, push_varint, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let bytes = hex.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16)?;
        let lo = (pair[1] as char).to_digit(16)?;
        out.push(u8::try_from((hi << 4) | lo).ok()?);
    }
    Some(out)
}

#[test]
fn thin_wire_limits_and_enum_discriminants_are_pinned() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(FRAME_KIND_DIRECT, 2);
    assert_eq!(WIRE_PROFILE_THIN, 0);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(ESP32_MAX_FRAME_RAM_STRIP_BYTES, 9_600);
    assert_eq!(THIN_MAX_RESUME_TOKEN_BYTES, 64);
    assert_eq!(THIN_MAX_PRESENCE_ITEMS, 32);
    assert_eq!(THIN_MAX_ROOM_ID_BYTES, 128);
    assert_eq!(THIN_MAX_LABEL_BYTES, 48);
    assert_eq!(THIN_MAX_EXTENSIONS, 6);
    assert_eq!(THIN_MAX_TLV_BYTES, 256);

    assert_eq!(
        ThinQos::from_wire(ThinQos::ControlCritical.wire()),
        Some(ThinQos::ControlCritical)
    );
    assert_eq!(
        ThinQos::from_wire(ThinQos::StateReliable.wire()),
        Some(ThinQos::StateReliable)
    );
    assert_eq!(
        ThinQos::from_wire(ThinQos::PresenceBestEffort.wire()),
        Some(ThinQos::PresenceBestEffort)
    );
    assert_eq!(ThinQos::from_wire(3), None);

    assert_eq!(
        ThinSyncState::from_wire(ThinSyncState::Live.wire()),
        Some(ThinSyncState::Live)
    );
    assert_eq!(
        ThinSyncState::from_wire(ThinSyncState::Stale.wire()),
        Some(ThinSyncState::Stale)
    );
    assert_eq!(
        ThinSyncState::from_wire(ThinSyncState::OfflineAuthored.wire()),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
}

#[test]
fn room_id_and_label_validation_enforce_bounds_and_forbidden_chars() {
    assert!(validate_room_id("lobby").is_ok());
    assert!(validate_room_id("room-42_east").is_ok());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());

    assert!(validate_label("door").is_ok());
    assert!(validate_label("").is_err());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());

    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\n'));
    assert!(!is_forbidden_id_char('a'));
}

#[test]
fn varint_cursor_and_golden_vectors_round_trip_canonically() {
    let samples = [0_u64, 1, 127, 128, 16_383, 16_384, u64::from(u32::MAX)];
    let mut buf = Vec::new();
    for sample in samples {
        push_varint(sample, &mut buf);
    }
    let mut cursor = Cursor::new(&buf);
    for expected in samples {
        let decoded = match cursor.take_varint(64) {
            Ok(v) => v,
            Err(_) => {
                assert!(false, "expected varint to decode cleanly");
                return;
            }
        };
        assert_eq!(decoded, expected);
    }
    assert_eq!(cursor.remaining(), 0);

    for hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = match decode_hex(hex) {
            Some(bytes) => bytes,
            None => {
                assert!(false, "expected valid hex golden vector");
                return;
            }
        };
        let frame = match decode_thin_frame(&raw) {
            Ok(frame) => frame,
            Err(_) => {
                assert!(false, "expected golden vector to decode");
                return;
            }
        };
        let reencoded = match encode_thin_frame(&frame) {
            Ok(bytes) => bytes,
            Err(_) => {
                assert!(false, "expected decoded golden frame to re-encode");
                return;
            }
        };
        assert_eq!(reencoded, raw);
    }
}
