//! Cloud wire framing performance bounds, canonical varint enforcement,
//! and strict trailing/truncation rejection tests for `id-wire`
//! (Refs #28004, Refs #27689, Refs #5855, Refs #5781).

use std::error::Error;

use id_wire::{
    Cursor, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_ROOM_ID_BYTES, ThinFrame, ThinMessage, ThinQos, ThinSyncState, ThinWireError,
    decode_thin_frame, encode_thin_frame, push_varint,
};

fn frame_with(seq: u64, message: ThinMessage) -> ThinFrame {
    ThinFrame {
        sender: [0x11u8; 32],
        recipient: Some([0x22u8; 32]),
        stream_id: 9,
        sequence: seq,
        timestamp_ms: 1_766_879_900_000,
        qos: ThinQos::StateReliable,
        sync_state: ThinSyncState::Live,
        message,
    }
}

#[test]
fn thin_frame_codec_enforces_exact_roundtrip_and_rejects_trailing_or_truncated()
-> Result<(), Box<dyn Error>> {
    let messages = [
        ThinMessage::SubscribeRoom {
            room_id: "fleet-prod".to_owned(),
            resume_token: Some(vec![0xCA, 0xFE, 0xBA, 0xBE]),
        },
        ThinMessage::UnsubscribeRoom {
            room_id: "fleet-prod".to_owned(),
        },
        ThinMessage::JournalHead {
            room_id: "fleet-prod".to_owned(),
            epoch: 7,
            head_seq: 1024,
            sync_state: ThinSyncState::Live.wire(),
        },
        ThinMessage::ConfirmAct {
            room_id: "fleet-prod".to_owned(),
            correlation_seq: 42,
            form_id: "rollout".to_owned(),
            action_id: "commit".to_owned(),
        },
    ];

    for (idx, msg) in messages.into_iter().enumerate() {
        msg.validate()?;
        let frame = frame_with((idx as u64) + 1, msg);
        let wire = encode_thin_frame(&frame)?;
        let decoded = decode_thin_frame(&wire)?;
        assert_eq!(decoded, frame);

        let mut trailing = wire.clone();
        trailing.push(0xFF);
        assert!(matches!(
            decode_thin_frame(&trailing),
            Err(ThinWireError::Trailing(1))
        ));

        let truncated = &wire[..wire.len() - 1];
        assert!(decode_thin_frame(truncated).is_err());
    }
    Ok(())
}

#[test]
fn thin_wire_varint_canonical_and_budget_constants_hold() -> Result<(), Box<dyn Error>> {
    assert!(THIN_MAX_ROOM_ID_BYTES > 0);
    assert!(THIN_MAX_LABEL_BYTES > 0);
    assert!(THIN_MAX_PRESENCE_ITEMS > 0);
    assert!(THIN_MAX_DISPLAY_STRIP_BYTES > 0);

    for &val in &[0u64, 1, 127, 128, 16_383, 16_384, u32::MAX as u64, u64::MAX] {
        let mut buf = Vec::new();
        push_varint(val, &mut buf);
        let mut cur = Cursor::new(&buf);
        let got = cur.take_varint(64)?;
        assert_eq!(got, val);
        assert_eq!(cur.remaining(), 0);
    }

    // Overlong encodings of 0 and 1 must be rejected as NonCanonical.
    for overlong in [&[0x80u8, 0x00][..], &[0x81u8, 0x00][..]] {
        let mut cur = Cursor::new(overlong);
        assert!(matches!(
            cur.take_varint(64),
            Err(ThinWireError::NonCanonical)
        ));
    }

    // Oversized room_id fails validation before wire encoding.
    let too_long_room = ThinMessage::UnsubscribeRoom {
        room_id: "r".repeat(THIN_MAX_ROOM_ID_BYTES + 1),
    };
    assert!(too_long_room.validate().is_err());
    Ok(())
}
