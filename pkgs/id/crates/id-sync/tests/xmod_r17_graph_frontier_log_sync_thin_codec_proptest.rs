//! Cross-module property-based tests for `graph_frontier`, `log_sync`, and `thin_codec`
//! (Run 17 audit slice: `graph_frontier+log_sync+thin_codec`).

use std::time::Duration;

use id_core::waiting::WaitingLimits;
use id_events::event_store::EventStore;
use id_store::store_traits::SharedEventStore;
use id_sync::graph_frontier::GraphFrontier;
use id_sync::log_sync::{SESSION_DEADLINE, SYNC_ALPN, SYNC_ALPN_V2, SyncError, Tally};
use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::relay_gate::MembershipFrontier;
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use id_wire::ThinWireError;
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn valid_room_id() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn valid_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,24}".prop_map(String::from)
}

fn valid_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn valid_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

fn valid_sync_state_byte() -> impl Strategy<Value = u8> {
    0_u8..=2_u8
}

fn valid_thin_message() -> impl Strategy<Value = ThinMessage> {
    prop_oneof![
        (
            valid_room_id(),
            proptest::option::of(proptest::collection::vec(any::<u8>(), 0..=32)),
        )
            .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
                room_id,
                resume_token,
            }),
        valid_room_id().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id }),
        (
            valid_room_id(),
            any::<u64>(),
            any::<u64>(),
            proptest::collection::vec(valid_label(), 0..=6),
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
            }),
        (
            valid_room_id(),
            any::<u64>(),
            any::<u64>(),
            proptest::collection::vec(valid_label(), 0..=4),
            proptest::collection::vec(valid_label(), 0..=4),
            valid_sync_state_byte(),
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
        (
            valid_room_id(),
            any::<u64>(),
            any::<u64>(),
            valid_sync_state_byte()
        )
            .prop_map(
                |(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
                    room_id,
                    epoch,
                    head_seq,
                    sync_state,
                }
            ),
        (valid_room_id(), any::<u64>(), valid_label(), valid_label()).prop_map(
            |(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id,
                correlation_seq,
                form_id,
                action_id,
            }
        ),
        (
            valid_room_id(),
            any::<u32>(),
            1_u16..=8_u16,
            any::<u16>(),
            1_u16..=16_u16,
            1_u16..=8_u16,
        )
            .prop_flat_map(
                |(room_id, frame_id, strip_count, y_offset, width, height)| {
                    let len = usize::from(width) * usize::from(height) * 2;
                    (
                        Just(room_id),
                        Just(frame_id),
                        0_u16..strip_count,
                        Just(strip_count),
                        Just(y_offset),
                        Just(width),
                        Just(height),
                        proptest::collection::vec(any::<u8>(), len..=len),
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
                )| ThinMessage::DisplayStrip {
                    room_id,
                    frame_id,
                    strip_index,
                    strip_count,
                    y_offset,
                    width,
                    height,
                    rgb565_bytes,
                },
            ),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn thin_message_encode_decode_roundtrip_and_canonical_bounds(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in valid_thin_qos(),
        sync_state in valid_sync_state(),
        msg in valid_thin_message(),
    ) {
        // Production decode rejects a frame whose SyncState TLV disagrees
        // with the sync_state embedded in a JournalHead/PresenceDelta
        // message (id-wire "sync_state mismatch"); align the frame state
        // with the message's own state byte (0=Live, 1=Stale,
        // 2=OfflineAuthored).
        let sync_state = match &msg {
            ThinMessage::JournalHead { sync_state: b, .. }
            | ThinMessage::PresenceDelta { sync_state: b, .. } => match b {
                0 => SyncState::Live,
                1 => SyncState::Stale,
                _ => SyncState::OfflineAuthored,
            },
            _ => sync_state,
        };
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )
        .map_err(|err| TestCaseError::fail(format!("encode_thin_frame failed: {err}")))?;

        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode_thin_frame failed: {err}")))?;

        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(
            meta.interest,
            Some(InterestScope::SingleRoom(msg.room_id().to_owned()))
        );
        prop_assert_eq!(decoded, msg);

        // Trailing bytes must always be rejected.
        let mut with_trailing = encoded;
        with_trailing.push(0xAA);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());
    }

    #[test]
    fn thin_codec_rejects_bulk_backfill_and_invalid_sync_state_or_strip(
        sender in any::<[u8; 32]>(),
        room_id in valid_room_id(),
        bad_sync_state in 3_u8..=u8::MAX,
        strip_count in 1_u16..=16_u16,
    ) {
        let ok_msg = ThinMessage::UnsubscribeRoom {
            room_id: room_id.clone(),
        };
        let bulk_err = encode_thin_frame(
            sender,
            1,
            1,
            1_000,
            QosTier::BulkBackfill,
            SyncState::Live,
            &ok_msg,
        );
        prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));

        let bad_head = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch: 1,
            head_seq: 1,
            sync_state: bad_sync_state,
        };
        prop_assert!(matches!(bad_head.validate(), Err(ThinWireError::Invalid(_))));

        let bad_strip = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 1,
            strip_index: strip_count,
            strip_count,
            y_offset: 0,
            width: 4,
            height: 2,
            rgb565_bytes: vec![0_u8; 16],
        };
        prop_assert!(matches!(bad_strip.validate(), Err(ThinWireError::Invalid(_))));
    }

    #[test]
    fn thin_codec_rejects_oversized_raw_buffer(extra in 1_usize..=256_usize) {
        let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert!(matches!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(len)) if len == THIN_MAX_FRAME_BYTES + extra
        ));
    }

    #[test]
    fn graph_frontier_fails_closed_on_malformed_or_unknown_ids(
        bad_origin in "[^0-9a-fA-F]{1,40}|[0-9a-f]{0,63}",
        bad_group in "[^0-9a-fA-F]{0,40}|[0-9a-f]{1,63}",
    ) {
        let dir = tempfile::tempdir()
            .map_err(|err| TestCaseError::fail(format!("tempdir failed: {err}")))?;
        let store = EventStore::open(dir.path(), WaitingLimits::default(), 0)
            .map_err(|err| TestCaseError::fail(format!("EventStore::open failed: {err}")))?;
        let frontier = GraphFrontier::new(SharedEventStore::new(store));

        prop_assert!(!frontier.is_authorized(&bad_origin, &bad_group));
    }
}

#[test]
fn log_sync_and_thin_codec_constants_hold() {
    assert_ne!(SYNC_ALPN, SYNC_ALPN_V2);
    assert!(SESSION_DEADLINE > Duration::ZERO);
    assert_eq!(
        Tally::default(),
        Tally {
            accepted: 0,
            duplicates: 0,
            held: 0,
            refused: 0,
            forks: 0,
            voided: 0,
        }
    );
    assert!(!SyncError::PullRefused.to_string().is_empty());
    assert!(THIN_MAX_DISPLAY_STRIP_BYTES < THIN_MAX_FRAME_BYTES);
    assert!(THIN_MAX_RESUME_TOKEN_BYTES > 0);
    assert!(THIN_MAX_PRESENCE_ITEMS > 0);
    assert!(THIN_MAX_LABEL_BYTES > 0);
}
