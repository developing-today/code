//! Property-based audit tests for `id_sync::thin_codec` (Run 68, Refs #4406).
//!
//! Covers canonical `FrameV1` + `ThinMessage` roundtrip across all seven
//! variants, `BulkBackfill` QoS rejection, `> THIN_MAX_FRAME_BYTES` pre-parse
//! rejection, trailing-byte and truncation rejection, display-strip dimension
//! checks, and presence/resume-token bounds.

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::FrameKind;
use proptest::prelude::*;

fn arb_id_string(max_len: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            prop::char::range('a', 'z'),
            prop::char::range('0', '9'),
            Just('-'),
            Just('_'),
        ],
        1..=max_len,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

fn arb_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn arb_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn arb_thin_message() -> impl Strategy<Value = ThinMessage> {
    let subscribe = (
        arb_id_string(16),
        proptest::option::of(proptest::collection::vec(
            any::<u8>(),
            0..=THIN_MAX_RESUME_TOKEN_BYTES,
        )),
    )
        .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
            room_id,
            resume_token,
        });

    let unsubscribe =
        arb_id_string(16).prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id });

    let snapshot = (
        arb_id_string(16),
        any::<u64>(),
        any::<u64>(),
        proptest::collection::vec(arb_id_string(12), 0..=8),
        proptest::collection::vec(any::<u8>(), 0..=32),
    )
        .prop_map(|(room_id, epoch, head_seq, presence, resume_token)| {
            ThinMessage::SnapshotJoin {
                room_id,
                epoch,
                head_seq,
                presence,
                resume_token,
            }
        });

    let presence_delta = (
        arb_id_string(16),
        any::<u64>(),
        any::<u64>(),
        proptest::collection::vec(arb_id_string(12), 0..=4),
        proptest::collection::vec(arb_id_string(12), 0..=4),
        0u8..=2u8,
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
        });

    let journal_head = (arb_id_string(16), any::<u64>(), any::<u64>(), 0u8..=2u8).prop_map(
        |(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state,
        },
    );

    let confirm_act = (
        arb_id_string(16),
        any::<u64>(),
        arb_id_string(THIN_MAX_LABEL_BYTES.min(16)),
        arb_id_string(THIN_MAX_LABEL_BYTES.min(16)),
    )
        .prop_map(
            |(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id,
                correlation_seq,
                form_id,
                action_id,
            },
        );

    let display_strip = (
        arb_id_string(12),
        any::<u32>(),
        1u16..=16u16,
        any::<u16>(),
        1u16..=16u16,
        1u16..=16u16,
    )
        .prop_flat_map(
            |(room_id, frame_id, strip_count, y_offset, width, height)| {
                let strip_index_strat = 0u16..strip_count;
                let pixel_len = usize::from(width) * usize::from(height) * 2;
                (
                    Just(room_id),
                    Just(frame_id),
                    strip_index_strat,
                    Just(strip_count),
                    Just(y_offset),
                    Just(width),
                    Just(height),
                    proptest::collection::vec(any::<u8>(), pixel_len..=pixel_len),
                )
            },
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
        );

    prop_oneof![
        subscribe,
        unsubscribe,
        snapshot,
        presence_delta,
        journal_head,
        confirm_act,
        display_strip,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_thin_frame_roundtrip_all_variants(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        msg in arb_thin_message(),
    ) {
        // Production decode rejects a frame whose SyncState TLV
        // disagrees with the sync_state embedded in a
        // JournalHead/PresenceDelta message ("sync_state mismatch",
        // pinned by `rich_and_thin_profile`); align the frame state
        // with the message's own state byte (0=Live, 1=Stale,
        // 2=OfflineAuthored), as in the r17 sibling suite.
        let sync_state = match &msg {
            ThinMessage::JournalHead { sync_state: b, .. }
            | ThinMessage::PresenceDelta { sync_state: b, .. } => match *b {
                0 => SyncState::Live,
                1 => SyncState::Stale,
                _ => SyncState::OfflineAuthored,
            },
            _ => sync_state,
        };
        let encoded = match encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "expected valid thin message to encode, got {:?}", err);
                return Ok(());
            }
        };

        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = match decode_thin_frame(&encoded) {
            Ok(parts) => parts,
            Err(err) => {
                prop_assert!(false, "expected encoded thin frame to decode, got {:?}", err);
                return Ok(());
            }
        };

        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, None);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(frame.kind, FrameKind::Direct.wire());
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(
            meta.interest,
            Some(InterestScope::SingleRoom(msg.room_id().to_owned()))
        );
        prop_assert_eq!(decoded_msg, msg);
    }

    #[test]
    fn prop_bulk_backfill_qos_always_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        msg in arb_thin_message(),
    ) {
        let res = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &msg,
        );
        prop_assert!(matches!(res, Err(ThinCodecError::Invalid(_))));
    }

    #[test]
    fn prop_oversized_raw_frame_rejected_before_parse(
        extra in 1usize..=64usize,
        fill in any::<u8>(),
    ) {
        let len = THIN_MAX_FRAME_BYTES + extra;
        let raw = vec![fill; len];
        let res = decode_thin_frame(&raw);
        prop_assert_eq!(res, Err(ThinCodecError::Oversized(len)));
    }

    #[test]
    fn prop_trailing_bytes_and_truncation_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_id_string(12),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let encoded = match encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        ) {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "unsubscribe should encode, got {:?}", err);
                return Ok(());
            }
        };

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        if with_trailing.len() <= THIN_MAX_FRAME_BYTES {
            let res = decode_thin_frame(&with_trailing);
            prop_assert!(matches!(res, Err(ThinCodecError::Trailing(_))));
        }

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(decode_thin_frame(truncated).is_err());
        }
    }

    #[test]
    fn prop_invalid_display_strip_and_bounds_rejected(
        sender in any::<[u8; 32]>(),
        room_id in arb_id_string(12),
        extra_token in 1usize..=16usize,
        extra_presence in 1usize..=4usize,
    ) {
        let bad_strip_count = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 0,
            y_offset: 0,
            width: 1,
            height: 1,
            rgb565_bytes: vec![0u8; 2],
        };
        prop_assert!(encode_thin_frame(
            sender, 1, 1, 1, QosTier::StateReliable, SyncState::Live, &bad_strip_count
        ).is_err());

        let oversized_strip = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: 0,
            strip_count: 1,
            y_offset: 0,
            width: 20,
            height: 20,
            rgb565_bytes: vec![0u8; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
        };
        prop_assert!(encode_thin_frame(
            sender, 1, 1, 1, QosTier::StateReliable, SyncState::Live, &oversized_strip
        ).is_err());

        let oversized_token = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token: Some(vec![7u8; THIN_MAX_RESUME_TOKEN_BYTES + extra_token]),
        };
        prop_assert!(encode_thin_frame(
            sender, 1, 1, 1, QosTier::ControlCritical, SyncState::Live, &oversized_token
        ).is_err());

        let too_many_presence = ThinMessage::SnapshotJoin {
            room_id,
            epoch: 1,
            head_seq: 1,
            presence: vec!["p".to_owned(); THIN_MAX_PRESENCE_ITEMS + extra_presence],
            resume_token: Vec::new(),
        };
        prop_assert!(encode_thin_frame(
            sender, 1, 1, 1, QosTier::StateReliable, SyncState::Live, &too_many_presence
        ).is_err());
    }
}
