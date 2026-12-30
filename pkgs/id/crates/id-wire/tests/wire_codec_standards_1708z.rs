//! Cross-platform wire standards, golden vector framing, and MCU limit tests for `id_wire`.

#![allow(missing_docs)]

use id_wire::{
    EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE, EXT_WIRE_PROFILE, FRAME_KIND_DIRECT,
    SCHEMA_MAJOR, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_EXTENSIONS, THIN_MAX_FRAME_BYTES,
    THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES,
    THIN_MAX_ROOM_ID_BYTES, THIN_MAX_TLV_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP,
    THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos, ThinSyncState, WIRE_PROFILE_THIN,
    decode_thin_frame, encode_thin_frame, is_forbidden_id_char, validate_label, validate_room_id,
};

fn decode_hex(hex: &str) -> Result<Vec<u8>, String> {
    if !hex.len().is_multiple_of(2) {
        return Err("odd hex length".to_owned());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = char::from(bytes[i])
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex at {i}"))?;
        let lo = char::from(bytes[i + 1])
            .to_digit(16)
            .ok_or_else(|| format!("invalid hex at {}", i + 1))?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Ok(out)
}

#[test]
fn thin_wire_constants_match_pinned_s3_16_contract() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(FRAME_KIND_DIRECT, 2);
    assert_eq!(WIRE_PROFILE_THIN, 0);
    assert_eq!(EXT_WIRE_PROFILE, 0x0020);
    assert_eq!(EXT_QOS_TIER, 0x0021);
    assert_eq!(EXT_SYNC_STATE, 0x0022);
    assert_eq!(EXT_INTEREST_SCOPE, 0x0023);

    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(THIN_MAX_RESUME_TOKEN_BYTES, 64);
    assert_eq!(THIN_MAX_PRESENCE_ITEMS, 32);
    assert_eq!(THIN_MAX_ROOM_ID_BYTES, 128);
    assert_eq!(THIN_MAX_LABEL_BYTES, 48);
    assert_eq!(THIN_MAX_EXTENSIONS, 6);
    assert_eq!(THIN_MAX_TLV_BYTES, 256);
}

#[test]
fn subscribe_room_round_trip_respects_resume_token_bounds() -> Result<(), String> {
    let max_token = vec![0x5Au8; THIN_MAX_RESUME_TOKEN_BYTES];
    let frame = ThinFrame {
        sender: [0x22u8; 32],
        recipient: None,
        stream_id: 1,
        sequence: 10,
        timestamp_ms: 1_766_941_680_000,
        qos: ThinQos::ControlCritical,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::SubscribeRoom {
            room_id: "roc-core-room".to_owned(),
            resume_token: Some(max_token),
        },
    };
    let encoded = encode_thin_frame(&frame).map_err(|err| format!("encode failed: {err}"))?;
    assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
    let decoded = decode_thin_frame(&encoded).map_err(|err| format!("decode failed: {err}"))?;
    assert_eq!(decoded, frame);

    // Oversized resume token (> 64 bytes) must be rejected.
    let bad_frame = ThinFrame {
        message: ThinMessage::SubscribeRoom {
            room_id: "roc-core-room".to_owned(),
            resume_token: Some(vec![0x5Au8; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
        },
        ..frame
    };
    assert!(bad_frame.message.validate().is_err());
    assert!(encode_thin_frame(&bad_frame).is_err());
    Ok(())
}

#[test]
fn decode_thin_frame_rejects_truncated_and_trailing_bytes_for_golden_vectors() -> Result<(), String>
{
    for (name, hex) in [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ] {
        let raw = decode_hex(hex)?;
        let decoded =
            decode_thin_frame(&raw).map_err(|err| format!("golden {name} decode failed: {err}"))?;
        let reencoded = encode_thin_frame(&decoded)
            .map_err(|err| format!("golden {name} reencode failed: {err}"))?;
        assert_eq!(reencoded, raw);

        // Truncated by 1 byte must fail.
        assert!(decode_thin_frame(&raw[..raw.len() - 1]).is_err());

        // Trailing garbage byte must fail.
        let mut with_trailing = raw;
        with_trailing.push(0x00);
        assert!(decode_thin_frame(&with_trailing).is_err());
    }
    Ok(())
}

#[test]
fn identifier_hygiene_enforces_exact_byte_limits_and_forbidden_chars() {
    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    let over_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1);
    assert!(validate_room_id(&max_room).is_ok());
    assert!(validate_room_id(&over_room).is_err());

    let max_label = "l".repeat(THIN_MAX_LABEL_BYTES);
    let over_label = "l".repeat(THIN_MAX_LABEL_BYTES + 1);
    assert!(validate_label(&max_label).is_ok());
    assert!(validate_label(&over_label).is_err());

    for ch in ['\0', '\r', '\n', '\u{200B}', '\u{202E}', '\u{FEFF}'] {
        assert!(is_forbidden_id_char(ch));
    }
    assert!(!is_forbidden_id_char('a'));
    assert!(!is_forbidden_id_char('-'));
}
