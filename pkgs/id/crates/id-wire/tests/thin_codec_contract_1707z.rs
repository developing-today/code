//! Integration contract tests for the zero-dependency `id-wire` thin codec
//! (`WireProfile::Thin`, `S3.16`, Refs #28004, Refs #27689).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fmt::Write as _;

use id_wire::{
    Cursor, ESP32_MAX_FRAME_RAM_STRIP_BYTES, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE,
    EXT_WIRE_PROFILE, FRAME_KIND_DIRECT, SCHEMA_MAJOR, THIN_MAX_DISPLAY_STRIP_BYTES,
    THIN_MAX_EXTENSIONS, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_RESUME_TOKEN_BYTES, THIN_MAX_ROOM_ID_BYTES, THIN_MAX_TLV_BYTES, THIN_VEC_CONFIRM,
    THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE, ThinFrame, ThinMessage, ThinQos,
    ThinSyncState, ThinWireError, WIRE_PROFILE_THIN, decode_thin_frame, decode_thin_message,
    encode_thin_frame, encode_thin_frame_ref, encode_thin_message, is_forbidden_id_char,
    push_bytes, push_str, push_varint, validate_label, validate_message, validate_room_id,
};

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn hex_decode(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0);
    hex.as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let s = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(s, 16).unwrap()
        })
        .collect()
}

#[test]
fn pinned_constants_and_golden_hex_vectors_decode_and_reencode_identically() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(THIN_MAX_FRAME_BYTES, 1024);
    assert_eq!(THIN_MAX_DISPLAY_STRIP_BYTES, 768);
    assert_eq!(ESP32_MAX_FRAME_RAM_STRIP_BYTES, 9_600);
    assert_eq!(THIN_MAX_RESUME_TOKEN_BYTES, 64);
    assert_eq!(THIN_MAX_PRESENCE_ITEMS, 32);
    assert_eq!(THIN_MAX_ROOM_ID_BYTES, 128);
    assert_eq!(THIN_MAX_LABEL_BYTES, 48);
    assert_eq!(THIN_MAX_EXTENSIONS, 6);
    assert_eq!(THIN_MAX_TLV_BYTES, 256);

    for vector in [
        THIN_VEC_SUBSCRIBE,
        THIN_VEC_CONFIRM,
        THIN_VEC_HEAD,
        THIN_VEC_STRIP,
    ] {
        let raw = hex_decode(vector);
        let frame = decode_thin_frame(&raw).unwrap();
        let reencoded = encode_thin_frame(&frame).unwrap();
        assert_eq!(hex_encode(&reencoded), vector);

        let via_ref = encode_thin_frame_ref(
            frame.sender,
            frame.recipient,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            frame.qos,
            frame.sync_state,
            &frame.message,
        )
        .unwrap();
        assert_eq!(via_ref, reencoded);
    }
}

#[test]
fn qos_and_sync_state_wire_discriminants_reject_bulk_backfill_and_unknown_bytes() {
    for (qos, expected) in [
        (ThinQos::ControlCritical, 0_u8),
        (ThinQos::StateReliable, 1_u8),
        (ThinQos::PresenceBestEffort, 2_u8),
    ] {
        assert_eq!(qos.wire(), expected);
        assert_eq!(ThinQos::from_wire(expected), Some(qos));
    }
    for bad in [3_u8, 4, 127, 255] {
        assert_eq!(ThinQos::from_wire(bad), None);
    }

    for (state, expected) in [
        (ThinSyncState::Live, 0_u8),
        (ThinSyncState::Stale, 1_u8),
        (ThinSyncState::OfflineAuthored, 2_u8),
    ] {
        assert_eq!(state.wire(), expected);
        assert_eq!(ThinSyncState::from_wire(expected), Some(state));
    }
    for bad in [3_u8, 4, 255] {
        assert_eq!(ThinSyncState::from_wire(bad), None);
    }
}

#[test]
fn message_boundary_limits_accept_exact_caps_and_reject_one_over() {
    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    assert_eq!(validate_room_id(&max_room), Ok(()));
    assert_eq!(
        validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)),
        Err(ThinWireError::Invalid("room_id length out of bounds"))
    );
    assert_eq!(
        validate_room_id(""),
        Err(ThinWireError::Invalid("room_id length out of bounds"))
    );
    assert_eq!(
        validate_room_id("room name"),
        Err(ThinWireError::Invalid("room_id has invalid characters"))
    );

    let max_label = "a".repeat(THIN_MAX_LABEL_BYTES);
    assert_eq!(validate_label(&max_label), Ok(()));
    assert_eq!(
        validate_label(&"a".repeat(THIN_MAX_LABEL_BYTES + 1)),
        Err(ThinWireError::Invalid("label length out of bounds"))
    );
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(!is_forbidden_id_char('A'));

    let ok_sub = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0x5A; THIN_MAX_RESUME_TOKEN_BYTES]),
    };
    assert_eq!(ok_sub.validate(), Ok(()));

    let bad_sub = ThinMessage::SubscribeRoom {
        room_id: "lobby".to_owned(),
        resume_token: Some(vec![0x5A; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
    };
    assert_eq!(
        validate_message(&bad_sub),
        Err(ThinWireError::Invalid("resume_token too long"))
    );

    let ok_presence: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("u{i}"))
        .collect();
    let ok_snap = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 10,
        presence: ok_presence.clone(),
        resume_token: vec![1, 2, 3],
    };
    assert_eq!(ok_snap.validate(), Ok(()));

    let mut over_presence = ok_presence;
    over_presence.push("overflow".to_owned());
    let bad_snap = ThinMessage::SnapshotJoin {
        room_id: "lobby".to_owned(),
        epoch: 1,
        head_seq: 10,
        presence: over_presence,
        resume_token: vec![1, 2, 3],
    };
    assert_eq!(bad_snap.validate(), Err(ThinWireError::PresenceFull));

    let bad_delta = ThinMessage::PresenceDelta {
        room_id: "lobby".to_owned(),
        epoch: 1,
        seq: 2,
        joined: (0..20).map(|i| format!("j{i}")).collect(),
        left: (0..13).map(|i| format!("l{i}")).collect(),
        sync_state: ThinSyncState::Live.wire(),
    };
    assert_eq!(bad_delta.validate(), Err(ThinWireError::PresenceFull));
}

#[test]
fn display_strip_validates_geometry_pixel_count_and_768_byte_budget() {
    let exact_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 24,
        height: 16,
        rgb565_bytes: vec![0xFF; THIN_MAX_DISPLAY_STRIP_BYTES],
    };
    assert_eq!(exact_strip.validate(), Ok(()));

    let frame = ThinFrame {
        sender: [0x11; 32],
        recipient: Some([0x22; 32]),
        stream_id: 1,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        qos: ThinQos::PresenceBestEffort,
        sync_state: ThinSyncState::Live,
        message: exact_strip,
    };
    let encoded = encode_thin_frame(&frame).unwrap();
    assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);
    assert_eq!(decode_thin_frame(&encoded), Ok(frame));

    let oversized_strip = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 385,
        height: 1,
        rgb565_bytes: vec![0x00; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    assert_eq!(
        oversized_strip.validate(),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );

    let mismatched_len = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 2,
        y_offset: 0,
        width: 4,
        height: 4,
        rgb565_bytes: vec![0xAA; 30],
    };
    assert_eq!(
        mismatched_len.validate(),
        Err(ThinWireError::Invalid("RGB565 length != width*height*2"))
    );

    let bad_index = ThinMessage::DisplayStrip {
        room_id: "lobby".to_owned(),
        frame_id: 1,
        strip_index: 2,
        strip_count: 2,
        y_offset: 0,
        width: 2,
        height: 2,
        rgb565_bytes: vec![0xAA; 8],
    };
    assert_eq!(
        bad_index.validate(),
        Err(ThinWireError::Invalid("invalid strip index/count"))
    );
}

#[test]
fn tlv_ordering_uniqueness_reserved_key_and_missing_required_entries_are_rejected() {
    fn build_raw_frame(extensions: &[(u16, Vec<u8>)]) -> Vec<u8> {
        let mut payload = Vec::new();
        encode_thin_message(
            &ThinMessage::UnsubscribeRoom {
                room_id: "lobby".to_owned(),
            },
            &mut payload,
        );

        let mut out = Vec::new();
        push_varint(u64::from(SCHEMA_MAJOR), &mut out);
        push_varint(0, &mut out);
        push_varint(u64::from(FRAME_KIND_DIRECT), &mut out);
        out.push(0);
        out.extend_from_slice(&[0x11; 32]);
        out.push(0);
        push_varint(1, &mut out);
        push_varint(1, &mut out);
        push_varint(1_700_000_000_000, &mut out);
        push_varint(u64::try_from(extensions.len()).unwrap(), &mut out);
        for (k, v) in extensions {
            push_varint(u64::from(*k), &mut out);
            push_bytes(v, &mut out);
        }
        push_bytes(&payload, &mut out);
        out
    }

    let mut interest = Vec::new();
    push_varint(0, &mut interest);
    push_str("lobby", &mut interest);

    let unsorted = build_raw_frame(&[
        (EXT_QOS_TIER, vec![ThinQos::ControlCritical.wire()]),
        (EXT_WIRE_PROFILE, vec![WIRE_PROFILE_THIN]),
        (EXT_SYNC_STATE, vec![ThinSyncState::Live.wire()]),
        (EXT_INTEREST_SCOPE, interest.clone()),
    ]);
    assert_eq!(
        decode_thin_frame(&unsorted),
        Err(ThinWireError::Invalid(
            "extensions must be sorted and unique"
        ))
    );

    let reserved_key = build_raw_frame(&[(0x0000, vec![0])]);
    assert_eq!(
        decode_thin_frame(&reserved_key),
        Err(ThinWireError::Invalid("reserved extension 0x0000"))
    );

    let unknown_ext = build_raw_frame(&[
        (EXT_WIRE_PROFILE, vec![WIRE_PROFILE_THIN]),
        (EXT_QOS_TIER, vec![ThinQos::ControlCritical.wire()]),
        (EXT_SYNC_STATE, vec![ThinSyncState::Live.wire()]),
        (EXT_INTEREST_SCOPE, interest.clone()),
        (0x0099, vec![1]),
    ]);
    assert_eq!(
        decode_thin_frame(&unknown_ext),
        Err(ThinWireError::Invalid(
            "unexpected extension TLV on Thin frame"
        ))
    );

    let missing_interest = build_raw_frame(&[
        (EXT_WIRE_PROFILE, vec![WIRE_PROFILE_THIN]),
        (EXT_QOS_TIER, vec![ThinQos::ControlCritical.wire()]),
        (EXT_SYNC_STATE, vec![ThinSyncState::Live.wire()]),
    ]);
    assert_eq!(
        decode_thin_frame(&missing_interest),
        Err(ThinWireError::Invalid("missing InterestScope TLV"))
    );
}

#[test]
fn cursor_and_message_decoder_reject_invalid_utf8_and_trailing_bytes() {
    let mut bad_utf8 = Vec::new();
    push_bytes(&[0xFF, 0xFE], &mut bad_utf8);
    let mut cur = Cursor::new(&bad_utf8);
    assert_eq!(
        cur.take_string(16),
        Err(ThinWireError::Invalid("invalid utf-8"))
    );

    let mut payload = Vec::new();
    encode_thin_message(
        &ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
        &mut payload,
    );
    let decoded = decode_thin_message(&payload).unwrap();
    assert_eq!(decoded.room_id(), "lobby");

    payload.push(0x42);
    assert_eq!(
        decode_thin_message(&payload),
        Err(ThinWireError::Trailing(1))
    );
}
