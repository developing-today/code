//! Golden vector round-trip and boundary validation tests for `id-wire`.

use id_wire::{
    SCHEMA_MAJOR, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES,
    THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinSyncState,
    decode_thin_frame, encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    if hex.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.chunks_exact(2) {
        let s = std::str::from_utf8(pair)?;
        out.push(u8::from_str_radix(s, 16)?);
    }
    Ok(out)
}

#[test]
fn golden_thin_vectors_roundtrip_byte_for_byte() -> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(SCHEMA_MAJOR, 1);
    for vec_hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(vec_hex)?;
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);
        let frame = decode_thin_frame(&raw)?;
        let reencoded = encode_thin_frame(&frame)?;
        assert_eq!(reencoded, raw);
    }
    Ok(())
}

#[test]
fn thin_wire_enums_and_identifier_boundaries_fail_closed() -> Result<(), Box<dyn std::error::Error>>
{
    for code in 0u8..=255u8 {
        if let Some(qos) = ThinQos::from_wire(code) {
            assert_eq!(qos.wire(), code);
        }
        if let Some(state) = ThinSyncState::from_wire(code) {
            assert_eq!(state.wire(), code);
        }
    }

    validate_room_id("lobby")?;
    validate_label("door")?;
    assert!(validate_room_id("").is_err());
    assert!(validate_label("").is_err());

    let too_long_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    assert!(validate_room_id(&too_long_room).is_err());

    let too_long_label = "l".repeat(THIN_MAX_LABEL_BYTES + 1);
    assert!(validate_label(&too_long_label).is_err());

    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\n'));
    assert!(!is_forbidden_id_char('a'));
    Ok(())
}
