//! Cross-platform thin-profile wire protocol parity, exhaustive discriminant sweep,
//! and boundary tests for `id-wire` (Refs #4403, #3447).

use std::error::Error;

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
fn wire_discriminants_exhaustive_u8_sweep_accepts_only_canonical_values() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);

    for raw in 0_u8..=255_u8 {
        match raw {
            0 => {
                assert_eq!(ThinQos::from_wire(raw), Some(ThinQos::ControlCritical));
                assert_eq!(ThinQos::ControlCritical.wire(), raw);
                assert_eq!(ThinSyncState::from_wire(raw), Some(ThinSyncState::Live));
                assert_eq!(ThinSyncState::Live.wire(), raw);
            }
            1 => {
                assert_eq!(ThinQos::from_wire(raw), Some(ThinQos::StateReliable));
                assert_eq!(ThinQos::StateReliable.wire(), raw);
                assert_eq!(ThinSyncState::from_wire(raw), Some(ThinSyncState::Stale));
                assert_eq!(ThinSyncState::Stale.wire(), raw);
            }
            2 => {
                assert_eq!(ThinQos::from_wire(raw), Some(ThinQos::PresenceBestEffort));
                assert_eq!(ThinQos::PresenceBestEffort.wire(), raw);
                assert_eq!(
                    ThinSyncState::from_wire(raw),
                    Some(ThinSyncState::OfflineAuthored)
                );
                assert_eq!(ThinSyncState::OfflineAuthored.wire(), raw);
            }
            _ => {
                assert_eq!(ThinQos::from_wire(raw), None);
                assert_eq!(ThinSyncState::from_wire(raw), None);
            }
        }
    }
}

#[test]
fn golden_vectors_are_distinct_and_reject_empty_oversize_and_control_chars()
-> Result<(), Box<dyn Error>> {
    let vectors = [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ];
    let mut encoded_frames = Vec::with_capacity(vectors.len());
    for vec_hex in vectors {
        let raw = decode_hex(vec_hex)?;
        let decoded = decode_thin_frame(&raw).map_err(|err| format!("{err:?}"))?;
        let reencoded = encode_thin_frame(&decoded).map_err(|err| format!("{err:?}"))?;
        assert_eq!(reencoded, raw);
        encoded_frames.push(reencoded);
    }

    // All four golden vectors must decode/encode to pairwise-distinct byte sequences.
    for i in 0..encoded_frames.len() {
        for j in (i + 1)..encoded_frames.len() {
            assert_ne!(encoded_frames[i], encoded_frames[j]);
        }
    }

    // Empty frame and oversize frames beyond THIN_MAX_FRAME_BYTES are rejected cleanly.
    assert!(decode_thin_frame(&[]).is_err());
    for extra in [1_usize, 64_usize] {
        let bad = vec![0_u8; THIN_MAX_FRAME_BYTES + extra];
        assert_eq!(
            decode_thin_frame(&bad),
            Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + extra))
        );
    }

    // Room ID and label validators reject control characters and length + 1.
    assert_eq!(validate_room_id("a"), Ok(()));
    assert_eq!(
        validate_room_id(&"x".repeat(THIN_MAX_ROOM_ID_BYTES)),
        Ok(())
    );
    assert!(validate_room_id("room\rreturn").is_err());
    assert!(validate_room_id(&"x".repeat(THIN_MAX_ROOM_ID_BYTES + 1)).is_err());

    assert_eq!(validate_label("ok"), Ok(()));
    assert_eq!(validate_label(&"y".repeat(THIN_MAX_LABEL_BYTES)), Ok(()));
    assert!(validate_label("tab\tchar").is_err());
    assert!(validate_label(&"y".repeat(THIN_MAX_LABEL_BYTES + 1)).is_err());
    Ok(())
}
