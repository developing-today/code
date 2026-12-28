//! Property-based tests for `id_sync::thin_codec` (Crate Audit 1A, Run 0310).
//!
//! Covers canonical `encode_thin_frame` / `decode_thin_frame` round-trips,
//! header & metadata preservation, `QosTier::BulkBackfill` refusal,
//! `THIN_MAX_FRAME_BYTES` oversized rejection, trailing-byte rejection,
//! and panic-free decoding of arbitrary byte slices.

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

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

fn arb_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn arb_message(room_id: String, sync_state: SyncState) -> impl Strategy<Value = ThinMessage> {
    let r0 = room_id.clone();
    let r1 = room_id.clone();
    let r2 = room_id.clone();
    let r3 = room_id;
    let ss = sync_state.wire();

    prop_oneof![
        proptest::option::of(proptest::collection::vec(
            any::<u8>(),
            0..=THIN_MAX_RESUME_TOKEN_BYTES,
        ))
        .prop_map(move |resume_token| ThinMessage::SubscribeRoom {
            room_id: r0.clone(),
            resume_token,
        }),
        Just(ThinMessage::UnsubscribeRoom { room_id: r1 }),
        (any::<u64>(), any::<u64>()).prop_map(move |(epoch, head_seq)| ThinMessage::JournalHead {
            room_id: r2.clone(),
            epoch,
            head_seq,
            sync_state: ss,
        }),
        (
            any::<u64>(),
            any::<u64>(),
            proptest::collection::vec("[a-z0-9]{1,8}", 0..=3),
            proptest::collection::vec("[a-z0-9]{1,8}", 0..=3),
        )
            .prop_map(
                move |(epoch, seq, joined, left)| ThinMessage::PresenceDelta {
                    room_id: r3.clone(),
                    epoch,
                    seq,
                    joined,
                    left,
                    sync_state: ss,
                }
            ),
    ]
}

proptest! {
    #[test]
    fn encode_decode_thin_frame_preserves_headers_metadata_and_message(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in arb_room_id(),
        extra_byte in any::<u8>(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom {
            room_id: room_id.clone(),
        };
        let bytes = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert!(bytes.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&bytes)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(meta.interest, Some(InterestScope::SingleRoom(room_id)));
        prop_assert_eq!(decoded, msg);

        // Appending a trailing byte must fail decoding.
        let mut with_trailing = bytes;
        with_trailing.push(extra_byte);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());
    }

    #[test]
    fn thin_message_variants_round_trip_deterministically(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        (sync_state, room_id, msg) in (arb_sync_state(), arb_room_id()).prop_flat_map(|(ss, r)| {
            let r_clone = r.clone();
            (Just(ss), Just(r), arb_message(r_clone, ss))
        }),
    ) {
        let b1 = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        let (_, _, decoded) = decode_thin_frame(&b1)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(&decoded, &msg);
        prop_assert_eq!(decoded.room_id(), room_id.as_str());

        let b2 = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &decoded)
            .map_err(|err| TestCaseError::fail(err.to_string()))?;
        prop_assert_eq!(b1, b2);
    }

    #[test]
    fn bulk_backfill_qos_is_rejected_for_thin_profile(
        sender in any::<[u8; 32]>(),
        room_id in arb_room_id(),
        sync_state in arb_sync_state(),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let res = encode_thin_frame(sender, 1, 1, 1, QosTier::BulkBackfill, sync_state, &msg);
        prop_assert!(matches!(res, Err(ThinCodecError::Invalid(_))));
    }

    #[test]
    fn oversized_and_arbitrary_bytes_never_panic_on_decode(
        extra in 1_usize..=128_usize,
        raw in proptest::collection::vec(any::<u8>(), 0..=256),
    ) {
        let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + extra];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + extra))
        );
        let _ = decode_thin_frame(&raw);
    }
}
