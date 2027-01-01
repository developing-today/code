//! Additive `#![no_std]` thin wire codec golden-vector round-trip, QoS/SyncState
//! decoding, frame-bound rejection, and identifier hygiene tests for `id-wire`
//! (`Refs #28004`).

use id_wire::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, String> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(format!("invalid hex byte: {b}")),
    }
}

#[test]
fn pinned_golden_vectors_round_trip_byte_identically() -> Result<(), Box<dyn std::error::Error>> {
    for vector in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(vector)?;
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);
        let decoded = decode_thin_frame(&raw)?;
        let reencoded = encode_thin_frame(&decoded)?;
        assert_eq!(reencoded, raw);
    }
    Ok(())
}

#[test]
fn qos_and_sync_state_wire_mappings_reject_bulk_backfill() {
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
    // BulkBackfill (3) is explicitly forbidden on WireProfile::Thin.
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::from_wire(255), None);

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
fn frame_bounds_reject_oversized_truncated_and_trailing_inputs()
-> Result<(), Box<dyn std::error::Error>> {
    let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    let valid = decode_hex(THIN_VEC_SUBSCRIBE)?;
    let truncated = &valid[..valid.len() - 3];
    assert_eq!(decode_thin_frame(truncated), Err(ThinWireError::Truncated));

    let mut with_trailing = valid;
    with_trailing.extend_from_slice(&[0xDE, 0xAD]);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinWireError::Trailing(2))
    );
    Ok(())
}

#[test]
fn identifier_hygiene_rejects_control_bidi_and_oversized_strings() {
    assert_eq!(validate_room_id("lobby"), Ok(()));
    assert!(matches!(
        validate_room_id(""),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)),
        Err(ThinWireError::Invalid(_))
    ));
    assert!(matches!(
        validate_room_id("lobby\u{200b}hidden"),
        Err(ThinWireError::Invalid(_))
    ));

    assert_eq!(validate_label("door-open"), Ok(()));
    assert!(matches!(validate_label(""), Err(ThinWireError::Invalid(_))));
    assert!(matches!(
        validate_label(&"x".repeat(THIN_MAX_LABEL_BYTES + 1)),
        Err(ThinWireError::Invalid(_))
    ));

    assert!(is_forbidden_id_char('\0'));
    assert!(is_forbidden_id_char('\u{00ad}'));
    assert!(is_forbidden_id_char('\u{200b}'));
    assert!(!is_forbidden_id_char('z'));
}
