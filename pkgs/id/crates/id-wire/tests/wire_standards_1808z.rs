//! Integration tests for `id-wire` canonical thin-profile wire standards.

use id_wire::{
    SCHEMA_MAJOR, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_ROOM_ID_BYTES,
    THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinQos, ThinSyncState,
    ThinWireError, decode_thin_frame, encode_thin_frame, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if hex.len() % 2 != 0 {
        return Err("odd hex length".to_owned());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for idx in (0..hex.len()).step_by(2) {
        let byte = u8::from_str_radix(&hex[idx..idx + 2], 16)
            .map_err(|err| format!("invalid hex byte at {idx}: {err}"))?;
        out.push(byte);
    }
    Ok(out)
}

#[test]
fn thin_qos_and_sync_state_wire_discriminants_reject_out_of_range() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);

    assert_eq!(ThinQos::from_wire(0), Some(ThinQos::ControlCritical));
    assert_eq!(ThinQos::from_wire(1), Some(ThinQos::StateReliable));
    assert_eq!(ThinQos::from_wire(2), Some(ThinQos::PresenceBestEffort));
    assert_eq!(ThinQos::from_wire(3), None);
    assert_eq!(ThinQos::ControlCritical.wire(), 0);
    assert_eq!(ThinQos::StateReliable.wire(), 1);
    assert_eq!(ThinQos::PresenceBestEffort.wire(), 2);

    assert_eq!(ThinSyncState::from_wire(0), Some(ThinSyncState::Live));
    assert_eq!(ThinSyncState::from_wire(1), Some(ThinSyncState::Stale));
    assert_eq!(
        ThinSyncState::from_wire(2),
        Some(ThinSyncState::OfflineAuthored)
    );
    assert_eq!(ThinSyncState::from_wire(3), None);
    assert_eq!(ThinSyncState::Live.wire(), 0);
    assert_eq!(ThinSyncState::Stale.wire(), 1);
    assert_eq!(ThinSyncState::OfflineAuthored.wire(), 2);
}

#[test]
fn room_id_and_label_validation_enforce_hygiene_and_length_bounds() {
    assert_eq!(validate_room_id("lobby"), Ok(()));
    assert_eq!(
        validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES)),
        Ok(())
    );
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id("room\nnewline").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());

    assert_eq!(validate_label("open"), Ok(()));
    assert_eq!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES)), Ok(()));
    assert!(validate_label("").is_err());
    assert!(validate_label("bad\x00label").is_err());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
}

#[test]
fn pinned_golden_hex_vectors_round_trip_byte_for_byte() -> Result<(), Box<dyn std::error::Error>> {
    let vectors = [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ];
    for vec_hex in vectors {
        let raw = decode_hex(vec_hex)?;
        assert!(raw.len() <= THIN_MAX_FRAME_BYTES);
        let decoded = decode_thin_frame(&raw).map_err(|err| format!("{err:?}"))?;
        let reencoded = encode_thin_frame(&decoded).map_err(|err| format!("{err:?}"))?;
        assert_eq!(reencoded, raw);
    }

    let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );
    Ok(())
}
