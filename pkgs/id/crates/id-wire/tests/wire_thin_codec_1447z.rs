//! Integration tests for `id_wire` `#![no_std]` thin postcard-v1 codec golden
//! vectors, hard 1 KiB frame bounds, QoS wire mapping, and identifier hygiene
//! (`Refs #28004`, `#27689`).

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD,
    THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinWireError, decode_thin_frame,
    encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex_str: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = hex_str.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err("odd hex length");
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

const fn hex_nibble(b: u8) -> Result<u8, &'static str> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err("invalid hex digit"),
    }
}

#[test]
fn golden_vectors_round_trip_and_reject_trailing_truncated_and_oversized_inputs()
-> Result<(), &'static str> {
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);

    for vector in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(vector)?;
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);

        let Ok(frame) = decode_thin_frame(&raw) else {
            return Err("golden vector failed to decode");
        };
        let Ok(reencoded) = encode_thin_frame(&frame) else {
            return Err("golden frame failed to re-encode");
        };
        assert_eq!(reencoded, raw);

        // Trailing bytes must be rejected.
        let mut with_trailing = raw.clone();
        with_trailing.push(0x00);
        assert_eq!(
            decode_thin_frame(&with_trailing),
            Err(ThinWireError::Trailing(1))
        );

        // Truncated input must be rejected.
        let truncated = &raw[..raw.len() - 1];
        assert!(matches!(
            decode_thin_frame(truncated),
            Err(ThinWireError::Truncated | ThinWireError::Invalid(_))
        ));
    }

    let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );
    Ok(())
}

#[test]
fn qos_mapping_forbids_bulk_backfill_and_identifier_hygiene_blocks_bidi_and_controls() {
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None);

    assert!(is_forbidden_id_char('\u{200b}'));
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\n'));
    assert!(!is_forbidden_id_char('a'));

    assert_eq!(validate_room_id("lobby-01"), Ok(()));
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id("room\u{200b}bad").is_err());

    assert_eq!(validate_label("open-door"), Ok(()));
    assert!(validate_label("bad\u{0000}label").is_err());
}
