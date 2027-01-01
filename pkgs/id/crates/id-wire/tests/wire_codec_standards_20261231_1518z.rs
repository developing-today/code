//! Cross-platform `#![no_std]` postcard-v1 thin wire codec standards tests:
//! golden vector byte-exact roundtrips, truncation/trailing/oversize frame
//! rejection, MCU display-strip and presence ceilings, and direct recipient
//! frame metadata preservation (Refs #28004, Refs #27689).

use std::error::Error;

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos,
    ThinSyncState, ThinWireError, decode_thin_frame, decode_thin_message, encode_thin_frame,
    encode_thin_message, validate_message,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        let hi = match pair[0] {
            b'0'..=b'9' => pair[0] - b'0',
            b'a'..=b'f' => pair[0] - b'a' + 10,
            b'A'..=b'F' => pair[0] - b'A' + 10,
            _ => return Err("invalid hex digit".to_owned()),
        };
        let lo = match pair[1] {
            b'0'..=b'9' => pair[1] - b'0',
            b'a'..=b'f' => pair[1] - b'a' + 10,
            b'A'..=b'F' => pair[1] - b'A' + 10,
            _ => return Err("invalid hex digit".to_owned()),
        };
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_byte_for_byte() -> Result<(), Box<dyn Error>> {
    for (name, hex_vec) in [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex(hex_vec)?;
        assert!(
            raw.len() <= THIN_MAX_FRAME_BYTES,
            "golden vector {name} exceeds frame cap"
        );
        let frame = decode_thin_frame(&raw)?;
        assert_eq!(frame.message.room_id(), "lobby");
        frame.message.validate()?;

        let reencoded = encode_thin_frame(&frame)?;
        assert_eq!(
            reencoded, raw,
            "golden vector {name} did not re-encode identically"
        );
    }
    Ok(())
}

#[test]
fn frame_decode_rejects_truncation_trailing_bytes_and_oversize_inputs() -> Result<(), Box<dyn Error>>
{
    let raw = decode_hex(THIN_VEC_SUBSCRIBE)?;

    for cut in 0..raw.len() {
        assert!(
            decode_thin_frame(&raw[..cut]).is_err(),
            "truncated prefix of length {cut} should fail"
        );
    }

    let mut with_trailing = raw;
    with_trailing.push(0x00);
    assert_eq!(
        decode_thin_frame(&with_trailing),
        Err(ThinWireError::Trailing(1))
    );

    let oversize = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversize),
        Err(ThinWireError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );
    Ok(())
}

#[test]
fn display_strip_and_presence_bounds_enforce_mcu_ceilings() -> Result<(), ThinWireError> {
    let max_strip = ThinMessage::DisplayStrip {
        room_id: "display-room".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 10,
        y_offset: 0,
        width: 16,
        height: 24,
        rgb565_bytes: vec![0xF8; THIN_MAX_DISPLAY_STRIP_BYTES],
    };
    validate_message(&max_strip)?;
    let mut encoded = Vec::new();
    encode_thin_message(&max_strip, &mut encoded);
    assert_eq!(decode_thin_message(&encoded)?, max_strip);

    let too_large_strip = ThinMessage::DisplayStrip {
        room_id: "display-room".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 10,
        y_offset: 0,
        width: 16,
        height: 25,
        rgb565_bytes: vec![0xF8; 800],
    };
    assert_eq!(
        validate_message(&too_large_strip),
        Err(ThinWireError::Oversized(800))
    );

    let mismatched_dims = ThinMessage::DisplayStrip {
        room_id: "display-room".to_owned(),
        frame_id: 9,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 8,
        height: 8,
        rgb565_bytes: vec![0x00; 10],
    };
    assert!(validate_message(&mismatched_dims).is_err());

    let max_presence: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("peer-{i:02}"))
        .collect();
    let valid_join = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 2,
        head_seq: 44,
        presence: max_presence.clone(),
        resume_token: vec![0x01, 0x02],
    };
    validate_message(&valid_join)?;
    let mut join_buf = Vec::new();
    encode_thin_message(&valid_join, &mut join_buf);
    assert_eq!(decode_thin_message(&join_buf)?, valid_join);

    let mut over_presence = max_presence;
    over_presence.push("peer-overflow".to_owned());
    let invalid_join = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 2,
        head_seq: 44,
        presence: over_presence,
        resume_token: vec![0x01, 0x02],
    };
    assert_eq!(
        validate_message(&invalid_join),
        Err(ThinWireError::PresenceFull)
    );
    Ok(())
}

#[test]
fn direct_frame_with_recipient_roundtrips_all_metadata_fields() -> Result<(), ThinWireError> {
    let frame = ThinFrame {
        sender: [0x11; 32],
        recipient: Some([0x22; 32]),
        stream_id: 7,
        sequence: 42,
        timestamp_ms: 1_767_200_000_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::OfflineAuthored,
        message: ThinMessage::ConfirmAct {
            room_id: "workshop".to_owned(),
            correlation_seq: 19,
            form_id: "deploy-gate".to_owned(),
            action_id: "approve".to_owned(),
        },
    };

    let bytes = encode_thin_frame(&frame)?;
    assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);
    let decoded = decode_thin_frame(&bytes)?;
    assert_eq!(decoded, frame);
    Ok(())
}
