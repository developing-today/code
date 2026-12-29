//! Zero-dependency thin wire codec round-trip, golden vector, and bound contract tests.
#![allow(missing_docs)]

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinFrame, ThinMessage, ThinQos, ThinSyncState, decode_thin_frame, encode_thin_frame,
    is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    let bytes = hex.as_bytes();
    if bytes.len() % 2 != 0 {
        return Err("odd hex length".to_owned());
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let s = core::str::from_utf8(pair).map_err(|e| e.to_string())?;
        let val = u8::from_str_radix(s, 16).map_err(|e| e.to_string())?;
        out.push(val);
    }
    Ok(out)
}

#[test]
fn qos_and_sync_state_wire_discriminants_reject_out_of_range() {
    for qos in [
        ThinQos::ControlCritical,
        ThinQos::StateReliable,
        ThinQos::PresenceBestEffort,
    ] {
        assert_eq!(ThinQos::from_wire(qos.wire()), Some(qos));
    }
    // BulkBackfill (3) is forbidden on Thin
    assert_eq!(ThinQos::from_wire(3), None);

    for state in [
        ThinSyncState::Live,
        ThinSyncState::Stale,
        ThinSyncState::OfflineAuthored,
    ] {
        assert_eq!(ThinSyncState::from_wire(state.wire()), Some(state));
    }
    assert_eq!(ThinSyncState::from_wire(3), None);
}

#[test]
fn identifier_hygiene_and_mcu_bounds_are_enforced() {
    assert!(validate_room_id("lobby").is_ok());
    assert!(validate_room_id("").is_err());
    assert!(validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());

    assert!(validate_label("open").is_ok());
    assert!(validate_label("").is_err());
    assert!(validate_label(&"l".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    assert!(is_forbidden_id_char('\n'));
    assert!(!is_forbidden_id_char('a'));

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
    assert!(oversized_strip.validate().is_err());
}

#[test]
fn thin_frame_roundtrips_and_decodes_pinned_golden_vectors()
-> Result<(), Box<dyn std::error::Error>> {
    let frame = ThinFrame {
        sender: [0x11; 32],
        recipient: None,
        stream_id: 1,
        sequence: 7,
        timestamp_ms: 1_700_000_000_000,
        qos: ThinQos::ControlCritical,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::ConfirmAct {
            room_id: "lobby".to_owned(),
            correlation_seq: 42,
            form_id: "door".to_owned(),
            action_id: "open".to_owned(),
        },
    };
    let encoded = encode_thin_frame(&frame)?;
    assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
    let decoded = decode_thin_frame(&encoded)?;
    assert_eq!(decoded, frame);

    for hex_vec in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = decode_hex(hex_vec)?;
        let parsed = decode_thin_frame(&raw)?;
        assert_eq!(parsed.message.room_id(), "lobby");
        let re_encoded = encode_thin_frame(&parsed)?;
        assert_eq!(re_encoded, raw);
    }
    Ok(())
}
