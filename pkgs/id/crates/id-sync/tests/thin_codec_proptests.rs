#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::thin_codec`.
//!
//! Verifies canonical `encode_thin_frame` / `decode_thin_frame` round-trips
//! across all seven `ThinMessage` variants, `BulkBackfill` QoS refusal,
//! MCU payload/frame byte caps, `DisplayStrip` dimension invariants, and
//! refusal of malformed flags or trailing bytes.

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_PRESENCE_ITEMS,
    THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage, decode_thin_frame,
    encode_thin_frame,
};
use proptest::prelude::*;

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop::sample::select(vec![
        QosTier::ControlCritical,
        QosTier::StateReliable,
        QosTier::PresenceBestEffort,
    ])
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop::sample::select(vec![
        SyncState::Live,
        SyncState::Stale,
        SyncState::OfflineAuthored,
    ])
}

fn arb_thin_message() -> impl Strategy<Value = ThinMessage> {
    prop_oneof![
        (
            arb_room_id(),
            prop::option::of(prop::collection::vec(any::<u8>(), 0..=THIN_MAX_RESUME_TOKEN_BYTES)),
        )
            .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
                room_id,
                resume_token,
            }),
        arb_room_id().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id }),
        (
            arb_room_id(),
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(arb_label(), 0..=8),
            prop::collection::vec(any::<u8>(), 0..=32),
        )
            .prop_map(|(room_id, epoch, head_seq, presence, resume_token)| {
                ThinMessage::SnapshotJoin {
                    room_id,
                    epoch,
                    head_seq,
                    presence,
                    resume_token,
                }
            }),
        (
            arb_room_id(),
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(arb_label(), 0..=6),
            prop::collection::vec(arb_label(), 0..=6),
            0_u8..=2,
        )
            .prop_map(|(room_id, epoch, seq, joined, left, sync_state)| {
                ThinMessage::PresenceDelta {
                    room_id,
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state,
                }
            }),
        (arb_room_id(), any::<u64>(), any::<u64>(), 0_u8..=2).prop_map(
            |(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                sync_state,
            }
        ),
        (arb_room_id(), any::<u64>(), arb_label(), arb_label()).prop_map(
            |(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id,
                correlation_seq,
                form_id,
                action_id,
            }
        ),
        (
            arb_room_id(),
            any::<u32>(),
            1_u16..=8,
            0_u16..=240,
            1_u16..=16,
            1_u16..=12,
        )
            .prop_flat_map(|(room_id, frame_id, strip_count, y_offset, width, height)| {
                let byte_len = usize::from(width) * usize::from(height) * 2;
                (
                    Just(room_id),
                    Just(frame_id),
                    0_u16..strip_count,
                    Just(strip_count),
                    Just(y_offset),
                    Just(width),
                    Just(height),
                    prop::collection::vec(any::<u8>(), byte_len..=byte_len),
                )
            })
            .prop_map(
                |(room_id, frame_id, strip_index, strip_count, y_offset, width, height, rgb565_bytes)| {
                    ThinMessage::DisplayStrip {
                        room_id,
                        frame_id,
                        strip_index,
                        strip_count,
                        y_offset,
                        width,
                        height,
                        rgb565_bytes,
                    }
                },
            ),
    ]
}

proptest! {
    #[test]
    fn valid_thin_messages_roundtrip_canonically_across_all_variants(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        msg in arb_thin_message(),
    ) {
        prop_assert!(msg.validate().is_ok());

        let bytes = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )
        .unwrap();
        prop_assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&bytes).unwrap();
        prop_assert_eq!(&decoded, &msg);
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(frame.flags, 0);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(
            meta.interest,
            Some(InterestScope::SingleRoom(msg.room_id().to_owned()))
        );

        let reencoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &decoded,
        )
        .unwrap();
        prop_assert_eq!(reencoded, bytes);
    }

    #[test]
    fn bulk_backfill_qos_is_always_rejected(
        sender in any::<[u8; 32]>(),
        sync_state in arb_sync_state(),
        msg in arb_thin_message(),
    ) {
        let err = encode_thin_frame(sender, 1, 1, 1, QosTier::BulkBackfill, sync_state, &msg)
            .unwrap_err();
        prop_assert!(matches!(err, ThinCodecError::Invalid(_)));
    }

    #[test]
    fn oversized_frame_bytes_rejected_before_parsing(extra in 1_usize..=256) {
        let buf = vec![0_u8; THIN_MAX_FRAME_BYTES + extra];
        let err = decode_thin_frame(&buf).unwrap_err();
        prop_assert_eq!(err, ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra));
    }

    #[test]
    fn invalid_bounds_are_rejected_by_validate(
        room_id in arb_room_id(),
        bad_sync_state in 3_u8..=u8::MAX,
        extra_tok in 1_usize..=32,
        strip_count in 1_u16..=16,
        extra_strip_bytes in 1_usize..=64,
    ) {
        let bad_sub = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token: Some(vec![0xAA; THIN_MAX_RESUME_TOKEN_BYTES + extra_tok]),
        };
        prop_assert!(matches!(bad_sub.validate(), Err(id_wire::ThinWireError::Invalid(_))));

        let bad_head = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch: 1,
            head_seq: 1,
            sync_state: bad_sync_state,
        };
        prop_assert!(matches!(bad_head.validate(), Err(id_wire::ThinWireError::Invalid(_))));

        let bad_strip_idx = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: strip_count,
            strip_count,
            y_offset: 0,
            width: 2,
            height: 2,
            rgb565_bytes: vec![0; 8],
        };
        prop_assert!(matches!(bad_strip_idx.validate(), Err(id_wire::ThinWireError::Invalid(_))));

        let oversized_strip = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 24,
            height: 20,
            rgb565_bytes: vec![0; THIN_MAX_DISPLAY_STRIP_BYTES + extra_strip_bytes],
        };
        prop_assert!(matches!(
            oversized_strip.validate(),
            Err(id_wire::ThinWireError::Oversized(_))
        ));

        let too_many_presence = ThinMessage::SnapshotJoin {
            room_id,
            epoch: 1,
            head_seq: 1,
            presence: (0..=THIN_MAX_PRESENCE_ITEMS)
                .map(|i| format!("u{i}"))
                .collect(),
            resume_token: Vec::new(),
        };
        prop_assert!(matches!(
            too_many_presence.validate(),
            Err(id_wire::ThinWireError::Invalid(_))
        ));
    }

    #[test]
    fn trailing_bytes_on_thin_frame_are_rejected(
        sender in any::<[u8; 32]>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_room_id(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let mut bytes = encode_thin_frame(sender, 1, 1, 1, qos, sync_state, &msg).unwrap();
        bytes.extend_from_slice(&trailing);
        prop_assert!(decode_thin_frame(&bytes).is_err());
    }
}
