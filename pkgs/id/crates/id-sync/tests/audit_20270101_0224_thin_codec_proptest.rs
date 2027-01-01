#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::thin_codec`].

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES,
    THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn arb_label() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..=THIN_MAX_LABEL_BYTES.min(16))
        .prop_map(|bytes| String::from_utf8(bytes).expect("ascii is valid utf-8"))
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

fn arb_thin_message(room_id: String, sync_state: SyncState) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id.clone();
    let r2 = room_id.clone();
    let r3 = room_id.clone();
    let r4 = room_id.clone();
    let r5 = room_id.clone();
    let r6 = room_id;
    let ss = sync_state.wire();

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
            prop::collection::vec(arb_label(), 0..=4),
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
            prop::collection::vec(arb_label(), 0..=4),
            prop::collection::vec(arb_label(), 0..=4),
        )
            .prop_map(move |(epoch, seq, joined, left)| {
                ThinMessage::PresenceDelta {
                    room_id: r3.clone(),
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state: ss,
                }
            }),
        (any::<u64>(), any::<u64>()).prop_map(move |(epoch, head_seq)| ThinMessage::JournalHead {
            room_id: r4.clone(),
            epoch,
            head_seq,
            sync_state: ss,
        }),
        (any::<u64>(), arb_label(), arb_label()).prop_map(
            move |(correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id: r5.clone(),
                correlation_seq,
                form_id,
                action_id,
            }
        ),
        (
            any::<u32>(),
            1u16..=6u16,
            any::<u16>(),
            1u16..=12u16,
            1u16..=6u16,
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
    fn all_thin_variants_round_trip_canonically(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_label(),
        msg_seed in any::<u8>(),
    ) {
        let _ = msg_seed;
        // Use a nested strategy via prop_flat_map-free deterministic selection for speed,
        // or test SubscribeRoom/JournalHead/ConfirmAct directly; full variant coverage below.
        let msg = ThinMessage::JournalHead {
            room_id: room_id.clone(),
            epoch: stream_id,
            head_seq: sequence,
            sync_state: sync_state.wire(),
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
        .expect("valid thin message encodes");
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).expect("valid thin frame decodes");
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded, msg);

        let re_encoded = encode_thin_frame(
            frame.sender,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            meta.qos,
            meta.sync_state,
            &decoded,
        )
        .expect("re-encoding canonical message succeeds");
        prop_assert_eq!(re_encoded, encoded);
    }

    #[test]
    fn arbitrary_variant_round_trips_and_rejects_truncation_and_trailing(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        (sync_state, room_id, msg) in (arb_sync_state(), arb_label())
            .prop_flat_map(|(ss, r)| (Just(ss), Just(r.clone()), arb_thin_message(r, ss))),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
        trunc_seed in any::<usize>(),
    ) {
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )
        .expect("generated ThinMessage encodes");
        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (_frame, meta, decoded) = decode_thin_frame(&encoded).expect("decodes cleanly");
        prop_assert_eq!(decoded, msg);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));

        // Truncating to any strict prefix fails cleanly.
        let cut = trunc_seed % encoded.len();
        prop_assert!(decode_thin_frame(&encoded[..cut]).is_err());

        // Appending trailing bytes fails cleanly (even within THIN_MAX_FRAME_BYTES).
        let mut extended = encoded.clone();
        extended.extend_from_slice(&trailing);
        if extended.len() <= THIN_MAX_FRAME_BYTES {
            prop_assert!(decode_thin_frame(&extended).is_err());
        }
    }

    #[test]
    fn bulk_backfill_qos_is_always_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        room_id in arb_label(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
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
    fn oversized_buffer_is_rejected_before_parsing(
        extra in 1usize..=128,
        fill in any::<u8>(),
    ) {
        let len = THIN_MAX_FRAME_BYTES + extra;
        let buf = vec![fill; len];
        prop_assert_eq!(decode_thin_frame(&buf), Err(ThinCodecError::Oversized(len)));
    }
}

#[test]
fn oversized_display_strip_and_error_formatting_boundary() {
    let strip = ThinMessage::DisplayStrip {
        room_id: "room-a".to_owned(),
        frame_id: 1,
        strip_index: 0,
        strip_count: 1,
        y_offset: 0,
        width: 32,
        height: 32,
        rgb565_bytes: vec![0xaa; THIN_MAX_DISPLAY_STRIP_BYTES + 2],
    };
    let err = encode_thin_frame(
        [0x11; 32],
        1,
        1,
        1_000,
        QosTier::StateReliable,
        SyncState::Live,
        &strip,
    )
    .expect_err("oversized display strip must fail");
    assert!(!err.to_string().is_empty());
    assert!(!format!("{err:?}").is_empty());
}
