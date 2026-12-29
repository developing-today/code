//! Exhaustive ThinMessage round-trips, varint boundary decoding, and MCU frame
//! budget hardening tests for `id-wire` (Refs #28004, Refs #27689).

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_ROOM_ID_BYTES, ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, push_varint,
};

fn wrap_frame(
    seq: u64,
    qos: ThinQos,
    sync_state: ThinSyncState,
    message: ThinMessage,
) -> ThinFrame {
    ThinFrame {
        sender: [0x22u8; 32],
        recipient: Some([0x33u8; 32]),
        stream_id: 7,
        sequence: seq,
        timestamp_ms: 1_766_842_920_000,
        qos,
        sync_state,
        message,
    }
}

#[test]
fn all_seven_thin_message_variants_roundtrip_deterministically() -> Result<(), String> {
    let cases = [
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            ThinMessage::SubscribeRoom {
                room_id: "ops-cloud".to_owned(),
                resume_token: Some(vec![0xDE, 0xAD, 0xBE, 0xEF]),
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::Live,
            ThinMessage::UnsubscribeRoom {
                room_id: "ops-cloud".to_owned(),
            },
        ),
        (
            ThinQos::StateReliable,
            ThinSyncState::Live,
            ThinMessage::SnapshotJoin {
                room_id: "ops-cloud".to_owned(),
                epoch: 3,
                head_seq: 99,
                presence: vec!["alice".to_owned(), "bob".to_owned()],
                resume_token: vec![1, 2, 3, 4],
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Stale,
            ThinMessage::PresenceDelta {
                room_id: "ops-cloud".to_owned(),
                epoch: 3,
                seq: 100,
                joined: vec!["carol".to_owned()],
                left: vec!["bob".to_owned()],
                sync_state: ThinSyncState::Stale.wire(),
            },
        ),
        (
            ThinQos::StateReliable,
            ThinSyncState::Live,
            ThinMessage::JournalHead {
                room_id: "ops-cloud".to_owned(),
                epoch: 3,
                head_seq: 105,
                sync_state: ThinSyncState::Live.wire(),
            },
        ),
        (
            ThinQos::ControlCritical,
            ThinSyncState::OfflineAuthored,
            ThinMessage::ConfirmAct {
                room_id: "ops-cloud".to_owned(),
                correlation_seq: 12,
                form_id: "deploy-gate".to_owned(),
                action_id: "approve".to_owned(),
            },
        ),
        (
            ThinQos::PresenceBestEffort,
            ThinSyncState::Live,
            ThinMessage::DisplayStrip {
                room_id: "ops-cloud".to_owned(),
                frame_id: 4,
                strip_index: 0,
                strip_count: 2,
                y_offset: 0,
                width: 16,
                height: 4,
                rgb565_bytes: vec![0xF8u8; 128],
            },
        ),
    ];

    for (idx, (qos, sync_state, msg)) in cases.into_iter().enumerate() {
        if msg.room_id() != "ops-cloud" {
            return Err(format!("case {idx} room_id mismatch: {}", msg.room_id()));
        }
        msg.validate()
            .map_err(|err| format!("case {idx} validation failed: {err}"))?;
        let frame = wrap_frame((idx as u64) + 1, qos, sync_state, msg);
        let wire =
            encode_thin_frame(&frame).map_err(|err| format!("case {idx} encode failed: {err}"))?;
        let decoded =
            decode_thin_frame(&wire).map_err(|err| format!("case {idx} decode failed: {err}"))?;
        if decoded != frame {
            return Err(format!("case {idx} round-trip mismatch"));
        }

        // Trailing garbage byte must always be rejected.
        let mut with_trailing = wire.clone();
        with_trailing.push(0x00);
        match decode_thin_frame(&with_trailing) {
            Err(ThinWireError::Trailing(1)) => {}
            other => {
                return Err(format!("case {idx} expected Trailing(1), got {other:?}"));
            }
        }

        // Truncated wire buffer must always be rejected.
        let truncated = &wire[..wire.len() - 1];
        if decode_thin_frame(truncated).is_ok() {
            return Err(format!("case {idx} accepted truncated frame"));
        }
    }
    Ok(())
}

#[test]
fn cursor_varint_boundaries_and_non_canonical_rejection() -> Result<(), String> {
    for &val in &[
        0u64,
        1,
        127,
        128,
        u16::MAX as u64,
        u32::MAX as u64,
        u64::MAX,
    ] {
        let mut buf = Vec::new();
        push_varint(val, &mut buf);
        let mut cur = Cursor::new(&buf);
        let decoded = cur
            .take_varint(64)
            .map_err(|err| format!("take_varint({val}) failed: {err}"))?;
        if decoded != val || cur.remaining() != 0 {
            return Err(format!(
                "varint round-trip mismatch for {val}: got {decoded}"
            ));
        }
    }

    // Overlong non-canonical encoding of 0: [0x80, 0x00].
    let non_canon = [0x80u8, 0x00];
    let mut cur = Cursor::new(&non_canon);
    match cur.take_varint(64) {
        Err(ThinWireError::NonCanonical) => {}
        other => {
            return Err(format!(
                "expected NonCanonical for [0x80, 0x00], got {other:?}"
            ));
        }
    }
    Ok(())
}

#[test]
fn mcu_payload_presence_and_identifier_limits_are_hardened() -> Result<(), String> {
    let over_strip = ThinMessage::DisplayStrip {
        room_id: "ops".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 385,
        height: 1,
        rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    if !matches!(over_strip.validate(), Err(ThinWireError::Oversized(_))) {
        return Err("expected Oversized for display strip exceeding 768 B".to_owned());
    }

    let too_many_presence: Vec<String> = (0..=THIN_MAX_PRESENCE_ITEMS)
        .map(|i| format!("u{i}"))
        .collect();
    let full_join = ThinMessage::SnapshotJoin {
        room_id: "ops".to_owned(),
        epoch: 1,
        head_seq: 1,
        presence: too_many_presence,
        resume_token: vec![1],
    };
    if full_join.validate() != Err(ThinWireError::PresenceFull) {
        return Err(format!(
            "expected PresenceFull for > {THIN_MAX_PRESENCE_ITEMS} items, got {:?}",
            full_join.validate()
        ));
    }

    let long_room = ThinMessage::UnsubscribeRoom {
        room_id: "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1),
    };
    if long_room.validate().is_ok() {
        return Err("expected rejection for room_id exceeding THIN_MAX_ROOM_ID_BYTES".to_owned());
    }

    let long_label = ThinMessage::ConfirmAct {
        room_id: "ops".to_owned(),
        correlation_seq: 1,
        form_id: "f".repeat(THIN_MAX_LABEL_BYTES + 1),
        action_id: "ok".to_owned(),
    };
    if long_label.validate().is_ok() {
        return Err("expected rejection for form_id exceeding THIN_MAX_LABEL_BYTES".to_owned());
    }
    Ok(())
}
