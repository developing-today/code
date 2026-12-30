//! Golden vector decode/re-encode identity, wire discriminant bounds, and
//! `ThinMessage::validate` ceiling tests for `id-wire`
//! (Refs #28004, Refs #27689).

use id_wire::{
    SCHEMA_MAJOR, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES,
    THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinMessage, ThinQos, ThinSyncState, decode_thin_frame, encode_thin_frame,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let pair = std::str::from_utf8(&bytes[idx..idx + 2]).map_err(|e| e.to_string())?;
        let val = u8::from_str_radix(pair, 16).map_err(|e| e.to_string())?;
        out.push(val);
        idx += 2;
    }
    Ok(out)
}

#[test]
fn golden_thin_vectors_decode_and_reencode_identically() -> Result<(), String> {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);

    for (label, hex_vec) in [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex(hex_vec)?;
        let frame = decode_thin_frame(&raw)
            .map_err(|e| format!("failed to decode golden vector {label}: {e:?}"))?;
        let reencoded = encode_thin_frame(&frame)
            .map_err(|e| format!("failed to re-encode golden vector {label}: {e:?}"))?;
        if reencoded != raw {
            return Err(format!(
                "re-encoded bytes drifted for golden vector {label}"
            ));
        }
        if frame.message.room_id() != "lobby" {
            return Err(format!(
                "unexpected room_id for golden vector {label}: {}",
                frame.message.room_id()
            ));
        }
    }
    Ok(())
}

#[test]
fn wire_discriminants_and_message_validation_enforce_documented_ceilings() {
    for qos in [
        ThinQos::ControlCritical,
        ThinQos::StateReliable,
        ThinQos::PresenceBestEffort,
    ] {
        assert_eq!(ThinQos::from_wire(qos.wire()), Some(qos));
    }
    assert_eq!(ThinQos::from_wire(0xFF), None);

    for state in [
        ThinSyncState::Live,
        ThinSyncState::Stale,
        ThinSyncState::OfflineAuthored,
    ] {
        assert_eq!(ThinSyncState::from_wire(state.wire()), Some(state));
    }
    assert_eq!(ThinSyncState::from_wire(0xFF), None);

    let oversized_room = ThinMessage::UnsubscribeRoom {
        room_id: "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1),
    };
    assert!(oversized_room.validate().is_err());

    let oversized_token = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0u8; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert!(oversized_token.validate().is_err());

    let oversized_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: (0..=THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("u{i}"))
            .collect(),
        resume_token: vec![1, 2],
    };
    assert!(oversized_presence.validate().is_err());
}
