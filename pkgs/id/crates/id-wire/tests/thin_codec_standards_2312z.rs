//! Integration contract tests for `id-wire` (`WireProfile::Thin` postcard-v1
//! `#![no_std]` + `alloc` codec): golden vectors, `Cursor` varint boundaries,
//! MCU payload ceilings, identifier hygiene, and TLV framing enforcement.
//!
//! Refs #28004, #27689.

use std::fmt::Write as _;

use id_wire::{
    Cursor, EXT_INTEREST_SCOPE, EXT_QOS_TIER, EXT_SYNC_STATE, EXT_WIRE_PROFILE, FRAME_KIND_DIRECT,
    SCHEMA_MAJOR, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_EXTENSIONS, THIN_MAX_FRAME_BYTES,
    THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES,
    THIN_MAX_ROOM_ID_BYTES, THIN_VEC_CONFIRM, THIN_VEC_HEAD, THIN_VEC_STRIP, THIN_VEC_SUBSCRIBE,
    ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError, WIRE_PROFILE_THIN,
    decode_thin_frame, decode_thin_message, encode_thin_frame, encode_thin_frame_ref,
    encode_thin_message, is_forbidden_id_char, push_bytes, push_str, push_str_vec, push_varint,
    validate_label, validate_message, validate_room_id,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn build_raw_frame(
    major: u64,
    minor: u64,
    kind: u64,
    flags: u8,
    rec_tag: u8,
    exts: &[(u64, &[u8])],
    payload: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    push_varint(major, &mut out);
    push_varint(minor, &mut out);
    push_varint(kind, &mut out);
    out.push(flags);
    out.extend_from_slice(&[0x11_u8; 32]);
    out.push(rec_tag);
    if rec_tag == 1 {
        out.extend_from_slice(&[0x22_u8; 32]);
    }
    push_varint(1, &mut out);
    push_varint(1, &mut out);
    push_varint(1_700_000_000_000, &mut out);
    push_varint(u64::try_from(exts.len()).unwrap_or(u64::MAX), &mut out);
    for (k, v) in exts {
        push_varint(*k, &mut out);
        push_bytes(v, &mut out);
    }
    push_bytes(payload, &mut out);
    out
}

#[test]
fn encode_thin_frame_ref_matches_owned_and_pinned_golden_vectors() -> TestResult {
    let cases = [
        (
            THIN_VEC_SUBSCRIBE,
            ThinFrame {
                sender: [0x11; 32],
                recipient: None,
                stream_id: 1,
                sequence: 1,
                timestamp_ms: 1_700_000_000_000,
                qos: ThinQos::ControlCritical,
                sync_state: ThinSyncState::Live,
                message: ThinMessage::SubscribeRoom {
                    room_id: "lobby".to_owned(),
                    resume_token: Some(vec![0xAA, 0xBB]),
                },
            },
        ),
        (
            THIN_VEC_CONFIRM,
            ThinFrame {
                sender: [0x11; 32],
                recipient: None,
                stream_id: 1,
                sequence: 2,
                timestamp_ms: 1_700_000_001_000,
                qos: ThinQos::ControlCritical,
                sync_state: ThinSyncState::OfflineAuthored,
                message: ThinMessage::ConfirmAct {
                    room_id: "lobby".to_owned(),
                    correlation_seq: 7,
                    form_id: "door".to_owned(),
                    action_id: "open".to_owned(),
                },
            },
        ),
        (
            THIN_VEC_HEAD,
            ThinFrame {
                sender: [0x22; 32],
                recipient: None,
                stream_id: 1,
                sequence: 3,
                timestamp_ms: 1_700_000_002_000,
                qos: ThinQos::StateReliable,
                sync_state: ThinSyncState::Live,
                message: ThinMessage::JournalHead {
                    room_id: "lobby".to_owned(),
                    epoch: 2,
                    head_seq: 42,
                    sync_state: ThinSyncState::Live.wire(),
                },
            },
        ),
        (
            THIN_VEC_STRIP,
            ThinFrame {
                sender: [0x22; 32],
                recipient: None,
                stream_id: 1,
                sequence: 4,
                timestamp_ms: 1_700_000_003_000,
                qos: ThinQos::PresenceBestEffort,
                sync_state: ThinSyncState::Stale,
                message: ThinMessage::DisplayStrip {
                    room_id: "lobby".to_owned(),
                    frame_id: 9,
                    strip_index: 0,
                    strip_count: 16,
                    y_offset: 0,
                    width: 8,
                    height: 2,
                    rgb565_bytes: [0xF8_u8, 0x00].repeat(16),
                },
            },
        ),
    ];

    for (expected_hex, frame) in cases {
        assert_eq!(frame.message.room_id(), "lobby");
        frame.message.validate()?;

        let encoded_owned = encode_thin_frame(&frame)?;
        let encoded_ref = encode_thin_frame_ref(
            frame.sender,
            frame.recipient,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            frame.qos,
            frame.sync_state,
            &frame.message,
        )?;
        assert_eq!(encoded_owned, encoded_ref);
        assert!(encoded_owned.len() <= THIN_MAX_FRAME_BYTES);
        assert_eq!(to_hex(&encoded_owned), expected_hex);
        assert_eq!(decode_thin_frame(&encoded_owned)?, frame);
    }
    Ok(())
}

#[test]
fn cursor_varint_and_length_prefixed_helpers_respect_exact_bounds() -> TestResult {
    let mut buf = Vec::new();
    for val in [
        0_u64,
        1,
        127,
        128,
        u64::from(u16::MAX),
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        push_varint(val, &mut buf);
    }
    push_str("alpha", &mut buf);
    push_str_vec(&["one".to_owned(), "two".to_owned()], &mut buf);

    let mut cur = Cursor::new(&buf);
    for expected in [
        0_u64,
        1,
        127,
        128,
        u64::from(u16::MAX),
        u64::from(u32::MAX),
        u64::MAX,
    ] {
        assert_eq!(cur.take_varint(64)?, expected);
    }
    assert_eq!(cur.take_string(16)?, "alpha");
    assert_eq!(
        cur.take_string_vec(4, 16)?,
        vec!["one".to_owned(), "two".to_owned()]
    );
    assert_eq!(cur.remaining(), 0);
    assert_eq!(cur.take_u8(), Err(ThinWireError::Truncated));

    let mut bad_utf8 = Vec::new();
    push_bytes(&[0xFF, 0xFE], &mut bad_utf8);
    assert_eq!(
        Cursor::new(&bad_utf8).take_string(8),
        Err(ThinWireError::Invalid("invalid utf-8"))
    );

    let mut too_many = Vec::new();
    push_str_vec(
        &["a".to_owned(), "b".to_owned(), "c".to_owned()],
        &mut too_many,
    );
    assert_eq!(
        Cursor::new(&too_many).take_string_vec(2, 8),
        Err(ThinWireError::PresenceFull)
    );

    let mut oversized_slice = Vec::new();
    push_bytes(&[0x42; 9], &mut oversized_slice);
    assert_eq!(
        Cursor::new(&oversized_slice).take_bytes(8),
        Err(ThinWireError::Oversized(9))
    );
    Ok(())
}

#[test]
fn validate_message_enforces_mcu_ceilings_and_identifier_hygiene() -> TestResult {
    let max_room = "r".repeat(THIN_MAX_ROOM_ID_BYTES);
    validate_room_id(&max_room)?;
    assert_eq!(
        validate_room_id(&"r".repeat(THIN_MAX_ROOM_ID_BYTES + 1)),
        Err(ThinWireError::Invalid("room_id length out of bounds"))
    );
    assert_eq!(
        validate_room_id("room with space"),
        Err(ThinWireError::Invalid("room_id has invalid characters"))
    );

    let max_label = "a".repeat(THIN_MAX_LABEL_BYTES);
    validate_label(&max_label)?;
    assert_eq!(
        validate_label(&"a".repeat(THIN_MAX_LABEL_BYTES + 1)),
        Err(ThinWireError::Invalid("label length out of bounds"))
    );
    assert!(is_forbidden_id_char('\u{202e}'));
    assert!(is_forbidden_id_char('\u{feff}'));
    assert!(!is_forbidden_id_char('A'));

    // SubscribeRoom resume_token ceiling: 64 passes, 65 fails.
    validate_message(&ThinMessage::SubscribeRoom {
        room_id: "r1".to_owned(),
        resume_token: Some(vec![0x55; THIN_MAX_RESUME_TOKEN_BYTES]),
    })?;
    assert_eq!(
        validate_message(&ThinMessage::SubscribeRoom {
            room_id: "r1".to_owned(),
            resume_token: Some(vec![0x55; THIN_MAX_RESUME_TOKEN_BYTES + 1]),
        }),
        Err(ThinWireError::Invalid("resume_token too long"))
    );

    // PresenceDelta combined joined + left ceiling: 32 passes, 33 returns PresenceFull.
    let half: Vec<String> = (0..THIN_MAX_PRESENCE_ITEMS / 2)
        .map(|i| format!("u{i}"))
        .collect();
    validate_message(&ThinMessage::PresenceDelta {
        room_id: "r1".to_owned(),
        epoch: 1,
        seq: 1,
        joined: half.clone(),
        left: half.clone(),
        sync_state: ThinSyncState::Live.wire(),
    })?;
    let mut overflow_left = half.clone();
    overflow_left.push("extra".to_owned());
    assert_eq!(
        validate_message(&ThinMessage::PresenceDelta {
            room_id: "r1".to_owned(),
            epoch: 1,
            seq: 1,
            joined: half,
            left: overflow_left,
            sync_state: ThinSyncState::Live.wire(),
        }),
        Err(ThinWireError::PresenceFull)
    );

    // DisplayStrip exact RGB565 cap (768 B) and geometry checks.
    validate_message(&ThinMessage::DisplayStrip {
        room_id: "r1".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 24,
        height: 16,
        rgb565_bytes: vec![0x00; THIN_MAX_DISPLAY_STRIP_BYTES],
    })?;
    assert_eq!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "r1".to_owned(),
            frame_id: 1,
            strip_index: 1,
            strip_count: 1,
            y_offset: 0,
            width: 2,
            height: 2,
            rgb565_bytes: vec![0x00; 8],
        }),
        Err(ThinWireError::Invalid("invalid strip index/count"))
    );
    assert_eq!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "r1".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 385,
            height: 1,
            rgb565_bytes: vec![0x00; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
        }),
        Err(ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 2))
    );
    assert_eq!(
        validate_message(&ThinMessage::DisplayStrip {
            room_id: "r1".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 4,
            height: 4,
            rgb565_bytes: vec![0x00; 30],
        }),
        Err(ThinWireError::Invalid("RGB565 length != width*height*2"))
    );
    Ok(())
}

#[test]
fn decode_thin_frame_rejects_header_tlv_and_message_violations() -> TestResult {
    let mut payload = Vec::new();
    encode_thin_message(
        &ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        },
        &mut payload,
    );
    assert_eq!(
        decode_thin_message(&payload)?,
        ThinMessage::UnsubscribeRoom {
            room_id: "lobby".to_owned(),
        }
    );

    let mut interest = Vec::new();
    push_varint(0, &mut interest);
    push_str("lobby", &mut interest);

    let valid_exts: [(u64, &[u8]); 4] = [
        (u64::from(EXT_WIRE_PROFILE), &[WIRE_PROFILE_THIN]),
        (u64::from(EXT_QOS_TIER), &[ThinQos::ControlCritical.wire()]),
        (u64::from(EXT_SYNC_STATE), &[ThinSyncState::Live.wire()]),
        (u64::from(EXT_INTEREST_SCOPE), &interest),
    ];

    // Wrong schema major
    let bad_major = build_raw_frame(
        2,
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &valid_exts,
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&bad_major),
        Err(ThinWireError::Invalid("unsupported schema major"))
    );

    // Wrong frame kind
    let bad_kind = build_raw_frame(u64::from(SCHEMA_MAJOR), 0, 1, 0, 0, &valid_exts, &payload);
    assert_eq!(
        decode_thin_frame(&bad_kind),
        Err(ThinWireError::Invalid("thin frame must be Direct (2)"))
    );

    // Bad recipient Option tag
    let bad_rec = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        2,
        &valid_exts,
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&bad_rec),
        Err(ThinWireError::Invalid("bad recipient Option tag"))
    );

    // Too many extensions (> THIN_MAX_EXTENSIONS)
    let many_exts: Vec<(u64, &[u8])> = (1..=u64::try_from(THIN_MAX_EXTENSIONS + 1).unwrap_or(7))
        .map(|k| (k, &[0_u8][..]))
        .collect();
    let too_many = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &many_exts,
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&too_many),
        Err(ThinWireError::Invalid(
            "too many extensions for Thin profile"
        ))
    );

    // Reserved extension 0x0000
    let reserved = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &[(0x0000, &[0])],
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&reserved),
        Err(ThinWireError::Invalid("reserved extension 0x0000"))
    );

    // Unsorted extensions
    let unsorted = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &[
            (u64::from(EXT_QOS_TIER), &[0]),
            (u64::from(EXT_WIRE_PROFILE), &[0]),
        ],
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&unsorted),
        Err(ThinWireError::Invalid(
            "extensions must be sorted and unique"
        ))
    );

    // BulkBackfill QoS (3) forbidden on Thin
    let bulk_qos = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &[
            (u64::from(EXT_WIRE_PROFILE), &[WIRE_PROFILE_THIN]),
            (u64::from(EXT_QOS_TIER), &[3]),
            (u64::from(EXT_SYNC_STATE), &[0]),
            (u64::from(EXT_INTEREST_SCOPE), &interest),
        ],
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&bulk_qos),
        Err(ThinWireError::Invalid("invalid QosTier"))
    );

    // Unexpected extension key
    let unknown_ext = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &[
            (u64::from(EXT_WIRE_PROFILE), &[WIRE_PROFILE_THIN]),
            (u64::from(EXT_QOS_TIER), &[0]),
            (u64::from(EXT_SYNC_STATE), &[0]),
            (u64::from(EXT_INTEREST_SCOPE), &interest),
            (0x0099, &[1]),
        ],
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&unknown_ext),
        Err(ThinWireError::Invalid(
            "unexpected extension TLV on Thin frame"
        ))
    );

    // Missing InterestScope TLV
    let missing_interest = build_raw_frame(
        u64::from(SCHEMA_MAJOR),
        0,
        u64::from(FRAME_KIND_DIRECT),
        0,
        0,
        &valid_exts[..3],
        &payload,
    );
    assert_eq!(
        decode_thin_frame(&missing_interest),
        Err(ThinWireError::Invalid("missing InterestScope TLV"))
    );

    // Verify Display messages on error variants
    assert!(ThinWireError::Oversized(1025).to_string().contains("1025"));
    assert_eq!(
        ThinWireError::Truncated.to_string(),
        "thin frame is truncated"
    );
    assert!(
        ThinWireError::Trailing(2)
            .to_string()
            .contains("2 trailing")
    );
    assert_eq!(
        ThinWireError::NonCanonical.to_string(),
        "thin frame is not canonically encoded"
    );
    assert_eq!(
        ThinWireError::PresenceFull.to_string(),
        "presence list exceeds limit"
    );
    Ok(())
}
