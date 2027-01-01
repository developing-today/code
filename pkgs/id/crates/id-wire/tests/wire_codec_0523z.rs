//! Additive integration tests for the `#![no_std]` `id_wire` thin codec (`#28004`, `#27689`):
//! golden vector stability, truncation/trailing/oversized rejection, and validator bounds.

use std::error::Error;

use id_wire::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, validate_label, validate_room_id,
};

fn parse_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let mut bytes = Vec::with_capacity(hex.len() / 2);
    for idx in (0..hex.len()).step_by(2) {
        let b = u8::from_str_radix(&hex[idx..idx + 2], 16)
            .map_err(|err| format!("hex parse error at {idx}: {err}"))?;
        bytes.push(b);
    }
    Ok(bytes)
}

#[test]
fn golden_vectors_roundtrip_and_reject_truncation_and_trailing_bytes() -> Result<(), Box<dyn Error>>
{
    for hex in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = parse_hex(hex)?;
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);

        let decoded = decode_thin_frame(&raw).map_err(|err| format!("{err:?}"))?;
        let reencoded = encode_thin_frame(&decoded).map_err(|err| format!("{err:?}"))?;
        assert_eq!(reencoded, raw);

        // Truncating by 1 byte must fail cleanly without panicking.
        let truncated = &raw[..raw.len() - 1];
        assert!(decode_thin_frame(truncated).is_err());

        // Appending 2 trailing bytes must fail with ThinWireError::Trailing(2).
        let mut with_trailing = raw.clone();
        with_trailing.extend_from_slice(&[0x00, 0xaa]);
        assert_eq!(
            decode_thin_frame(&with_trailing),
            Err(ThinWireError::Trailing(2))
        );
    }
    Ok(())
}

#[test]
fn validators_and_discriminants_enforce_strict_wire_contract() {
    // Exhaustive discriminant validity check.
    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None);

    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);

    // Oversized buffer rejected before decode.
    let over = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&over),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    // Room ID and label empty, exact-max, max+1, and control-char checks.
    assert!(validate_room_id("").is_err());
    assert_eq!(
        validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES)),
        Ok(())
    );
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());
    assert!(validate_room_id("room\x00null").is_err());

    assert!(validate_label("").is_err());
    assert_eq!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES)), Ok(()));
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    assert!(validate_label("label\nnewline").is_err());
}
