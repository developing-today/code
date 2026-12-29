//! Golden vector decoding, round-trip framing, identifier hygiene, and
//! MCU-bound limit enforcement tests for `id_wire` (Refs #28004, #27689).

use id_wire::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos,
    ThinSyncState, ThinWireError, decode_thin_frame, encode_thin_frame, is_forbidden_id_char,
    validate_label, validate_room_id,
};

fn hex_decode(hex: &str) -> Result<Vec<u8>, String> {
    if hex.len() % 2 != 0 {
        return Err("odd hex length".to_owned());
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hi = (bytes[i] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex char at {i}"))?;
        let lo = (bytes[i + 1] as char)
            .to_digit(16)
            .ok_or_else(|| format!("bad hex char at {}", i + 1))?;
        out.push(((hi << 4) | lo) as u8);
        i += 2;
    }
    Ok(out)
}

#[test]
fn pinned_golden_vectors_decode_and_reencode_byte_for_byte() -> Result<(), String> {
    for (name, hex) in [
        ("subscribe", THIN_VEC_SUBSCRIBE),
        ("confirm", THIN_VEC_CONFIRM),
        ("head", THIN_VEC_HEAD),
        ("strip", THIN_VEC_STRIP),
    ] {
        let raw = hex_decode(hex)?;
        let decoded =
            decode_thin_frame(&raw).map_err(|err| format!("decode golden {name} failed: {err}"))?;
        decoded
            .message
            .validate()
            .map_err(|err| format!("validate golden {name} failed: {err}"))?;
        let reencoded = encode_thin_frame(&decoded)
            .map_err(|err| format!("reencode golden {name} failed: {err}"))?;
        if reencoded != raw {
            return Err(format!(
                "golden vector {name} did not round-trip identically"
            ));
        }
    }
    Ok(())
}

#[test]
fn qos_sync_state_wire_bytes_and_identifier_hygiene() -> Result<(), String> {
    for (qos, byte) in [
        (ThinQos::ControlCritical, 0u8),
        (ThinQos::StateReliable, 1u8),
        (ThinQos::PresenceBestEffort, 2u8),
    ] {
        if qos.wire() != byte || ThinQos::from_wire(byte) != Some(qos) {
            return Err(format!("ThinQos wire round-trip failed for {qos:?}"));
        }
    }
    if ThinQos::from_wire(3).is_some() {
        return Err("BulkBackfill (3) must be forbidden on ThinQos".to_owned());
    }

    for (state, byte) in [
        (ThinSyncState::Live, 0u8),
        (ThinSyncState::Stale, 1u8),
        (ThinSyncState::OfflineAuthored, 2u8),
    ] {
        if state.wire() != byte || ThinSyncState::from_wire(byte) != Some(state) {
            return Err(format!(
                "ThinSyncState wire round-trip failed for {state:?}"
            ));
        }
    }
    if ThinSyncState::from_wire(3).is_some() {
        return Err("unknown ThinSyncState wire byte must return None".to_owned());
    }

    validate_room_id("lobby-1216z").map_err(|err| format!("valid room id failed: {err}"))?;
    validate_label("alice").map_err(|err| format!("valid label failed: {err}"))?;

    for bad_ch in ['\0', '\n', '\u{200B}', '\u{202E}', '\u{FEFF}'] {
        if !is_forbidden_id_char(bad_ch) {
            return Err(format!("expected {bad_ch:?} to be forbidden"));
        }
    }
    if validate_room_id("").is_ok() || validate_room_id("bad\u{202E}room").is_ok() {
        return Err("empty or BiDi-override room_id must be rejected".to_owned());
    }
    if validate_label("").is_ok() || validate_label("bad\nlabel").is_ok() {
        return Err("empty or control-char label must be rejected".to_owned());
    }
    Ok(())
}

#[test]
fn frame_limits_presence_cap_and_truncation_trailing_rejections() -> Result<(), String> {
    let valid_frame = ThinFrame {
        sender: [0x11u8; 32],
        recipient: None,
        stream_id: 7,
        sequence: 42,
        timestamp_ms: 1_766_837_760_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message: ThinMessage::JournalHead {
            room_id: "lobby".to_owned(),
            epoch: 3,
            head_seq: 99,
            sync_state: ThinSyncState::Live.wire(),
        },
    };
    let encoded = encode_thin_frame(&valid_frame)
        .map_err(|err| format!("encode valid frame failed: {err}"))?;
    if encoded.len() > THIN_MAX_FRAME_BYTES {
        return Err("valid frame exceeded THIN_MAX_FRAME_BYTES".to_owned());
    }
    if decode_thin_frame(&encoded[..encoded.len() - 1]) != Err(ThinWireError::Truncated) {
        return Err("truncated frame must fail with Truncated".to_owned());
    }
    let mut with_trailing = encoded.clone();
    with_trailing.push(0xAA);
    if decode_thin_frame(&with_trailing) != Err(ThinWireError::Trailing(1)) {
        return Err("trailing byte must fail with Trailing(1)".to_owned());
    }

    // Presence list above THIN_MAX_PRESENCE_ITEMS must fail with PresenceFull.
    let too_many_presence = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: (0..=THIN_MAX_PRESENCE_ITEMS)
            .map(|i| format!("p{i}"))
            .collect(),
        resume_token: vec![1, 2],
    };
    if too_many_presence.validate() != Err(ThinWireError::PresenceFull) {
        return Err("oversized presence list must fail with PresenceFull".to_owned());
    }

    // DisplayStrip exceeding THIN_MAX_DISPLAY_STRIP_BYTES must fail with Oversized.
    let huge_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 20,
        height: 20,
        rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    if !matches!(huge_strip.validate(), Err(ThinWireError::Oversized(_))) {
        return Err("oversized display strip must fail with Oversized".to_owned());
    }
    Ok(())
}
