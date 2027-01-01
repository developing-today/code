//! Property-based tests for `id_sync::thin_codec`.
//!
//! Covers canonical `encode_thin_frame` / `decode_thin_frame` round-trips
//! across all seven `ThinMessage` variants, `QosTier::BulkBackfill` refusal,
//! 1 KiB frame cap enforcement, display-strip and presence validation bounds,
//! and panic-free rejection of arbitrary malformed wire bytes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn valid_qos_strategy() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn sync_state_strategy() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn valid_label_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn valid_thin_message_strategy(
    room_id: String,
    sync_state: SyncState,
) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id.clone();
    let r2 = room_id.clone();
    let r3 = room_id.clone();
    let r4 = room_id.clone();
    let r5 = room_id.clone();
    let r6 = room_id;
    let ss_byte = sync_state.wire();

    prop_oneof![
        prop::option::of(prop::collection::vec(
            any::<u8>(),
            0..=THIN_MAX_RESUME_TOKEN_BYTES
        ))
        .prop_map(move |resume_token| ThinMessage::SubscribeRoom {
            room_id: r0.clone(),
            resume_token,
        }),
        Just(ThinMessage::UnsubscribeRoom { room_id: r1 }),
        (
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(valid_label_strategy(), 0..=8),
            prop::collection::vec(any::<u8>(), 0..=THIN_MAX_RESUME_TOKEN_BYTES),
        )
            .prop_map(move |(epoch, head_seq, presence, resume_token)| {
                ThinMessage::SnapshotJoin {
                    room_id: r2.clone(),
                    epoch,
                    head_seq,
                    presence,
                    resume_token,
                }
            }),
        (
            any::<u64>(),
            any::<u64>(),
            prop::collection::vec(valid_label_strategy(), 0..=6),
            prop::collection::vec(valid_label_strategy(), 0..=6),
        )
            .prop_map(
                move |(epoch, seq, joined, left)| ThinMessage::PresenceDelta {
                    room_id: r3.clone(),
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state: ss_byte,
                }
            ),
        (any::<u64>(), any::<u64>()).prop_map(move |(epoch, head_seq)| ThinMessage::JournalHead {
            room_id: r4.clone(),
            epoch,
            head_seq,
            sync_state: ss_byte,
        }),
        (any::<u64>(), valid_label_strategy(), valid_label_strategy()).prop_map(
            move |(correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id: r5.clone(),
                correlation_seq,
                form_id,
                action_id,
            }
        ),
        (
            any::<u32>(),
            1u16..=8u16,
            any::<u16>(),
            1u16..=16u16,
            1u16..=8u16,
        )
            .prop_map(move |(frame_id, strip_count, y_offset, width, height)| {
                let len = usize::from(width) * usize::from(height) * 2;
                ThinMessage::DisplayStrip {
                    room_id: r6.clone(),
                    frame_id,
                    strip_index: 0,
                    strip_count,
                    y_offset,
                    width,
                    height,
                    rgb565_bytes: vec![0x5a; len],
                }
            }),
    ]
}

proptest! {
    #[test]
    fn encode_decode_round_trips_all_valid_thin_messages(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in valid_qos_strategy(),
        (msg, ss) in ("[a-z0-9_-]{1,20}", sync_state_strategy()).prop_flat_map(|(r, s)| {
            valid_thin_message_strategy(r, s).prop_map(move |m| (m, s))
        }),
    ) {
        let encoded = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, ss, &msg).unwrap();
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, ss);
        prop_assert_eq!(
            meta.interest,
            Some(InterestScope::SingleRoom(msg.room_id().to_owned()))
        );
        prop_assert_eq!(decoded, msg);
    }

    #[test]
    fn bulk_backfill_and_oversized_wire_bytes_are_rejected(
        sender in any::<[u8; 32]>(),
        room_id in "[a-z0-9_-]{1,16}",
        extra in 1usize..=64usize,
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        prop_assert!(matches!(
            encode_thin_frame(sender, 1, 1, 1, QosTier::BulkBackfill, SyncState::Live, &msg),
            Err(ThinCodecError::Invalid(_))
        ));

        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra))
        );
    }

    #[test]
    fn thin_message_boundary_violations_are_rejected(
        bad_sync_state in 3u8..=255u8,
        extra_tok in 1usize..=16usize,
        extra_label in 1usize..=16usize,
    ) {
        // Unknown sync_state byte on JournalHead.
        let bad_head = ThinMessage::JournalHead {
            room_id: "room-1".to_owned(),
            epoch: 1,
            head_seq: 1,
            sync_state: bad_sync_state,
        };
        prop_assert!(bad_head.validate().is_err());

        // Resume token over THIN_MAX_RESUME_TOKEN_BYTES.
        let bad_sub = ThinMessage::SubscribeRoom {
            room_id: "room-1".to_owned(),
            resume_token: Some(vec![0u8; THIN_MAX_RESUME_TOKEN_BYTES + extra_tok]),
        };
        prop_assert!(bad_sub.validate().is_err());

        // Overlong form_id label over THIN_MAX_LABEL_BYTES.
        let bad_act = ThinMessage::ConfirmAct {
            room_id: "room-1".to_owned(),
            correlation_seq: 1,
            form_id: "a".repeat(THIN_MAX_LABEL_BYTES + extra_label),
            action_id: "ok".to_owned(),
        };
        prop_assert!(bad_act.validate().is_err());

        // Presence list over THIN_MAX_PRESENCE_ITEMS.
        let bad_snap = ThinMessage::SnapshotJoin {
            room_id: "room-1".to_owned(),
            epoch: 1,
            head_seq: 1,
            presence: (0..=THIN_MAX_PRESENCE_ITEMS).map(|i| format!("p{i}")).collect(),
            resume_token: Vec::new(),
        };
        prop_assert!(bad_snap.validate().is_err());

        // DisplayStrip over THIN_MAX_DISPLAY_STRIP_BYTES returns Oversized.
        let over_strip = ThinMessage::DisplayStrip {
            room_id: "room-1".to_owned(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 20,
            height: 20,
            rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 32],
        };
        prop_assert_eq!(
            over_strip.validate(),
            Err(id_wire::ThinWireError::Oversized(THIN_MAX_DISPLAY_STRIP_BYTES + 32))
        );

        // DisplayStrip with strip_index >= strip_count is rejected.
        let bad_strip_idx = ThinMessage::DisplayStrip {
            room_id: "room-1".to_owned(),
            frame_id: 1,
            strip_index: 2,
            strip_count: 2,
            y_offset: 0,
            width: 2,
            height: 2,
            rgb565_bytes: vec![0u8; 8],
        };
        prop_assert!(bad_strip_idx.validate().is_err());
    }

    #[test]
    fn arbitrary_garbage_bytes_never_panic_on_decode(
        garbage in prop::collection::vec(any::<u8>(), 0..=1100),
    ) {
        let _ = decode_thin_frame(&garbage);
    }
}

fn arb_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,24}"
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
            prop::option::of(prop::collection::vec(
                any::<u8>(),
                0..=THIN_MAX_RESUME_TOKEN_BYTES
            )),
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
            .prop_flat_map(
                |(room_id, frame_id, strip_count, y_offset, width, height)| {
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
                }
            )
            .prop_map(
                |(
                    room_id,
                    frame_id,
                    strip_index,
                    strip_count,
                    y_offset,
                    width,
                    height,
                    rgb565_bytes,
                )| {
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

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop::sample::select(vec![
        QosTier::ControlCritical,
        QosTier::StateReliable,
        QosTier::PresenceBestEffort,
    ])
}
