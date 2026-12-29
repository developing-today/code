//! Property-based audit suite for `thin_codec` (#27689, #28004).
//!
//! Covers:
//! - Canonical `encode_thin_frame` -> `decode_thin_frame` round-trip invariants
//!   across `SubscribeRoom`, `UnsubscribeRoom`, `JournalHead`, and `ConfirmAct`.
//! - `QosTier::BulkBackfill` rejection on the `Thin` profile.
//! - Oversized frame rejection (`> THIN_MAX_FRAME_BYTES`) before parsing.
//! - Truncated and trailing-byte frame rejection without panics.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError,
    ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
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

fn arb_label() -> impl Strategy<Value = String> {
    let max = THIN_MAX_LABEL_BYTES.min(24);
    prop::collection::vec(b'a'..=b'z', 1..=max)
        .prop_map(|bytes| String::from_utf8(bytes).unwrap())
}

fn arb_thin_message() -> impl Strategy<Value = ThinMessage> {
    let token_max = THIN_MAX_RESUME_TOKEN_BYTES.min(32);
    prop_oneof![
        (
            arb_label(),
            prop::option::of(prop::collection::vec(any::<u8>(), 0..=token_max)),
        )
            .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
                room_id,
                resume_token,
            }),
        arb_label().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id }),
        (arb_label(), any::<u64>(), any::<u64>(), arb_sync_state()).prop_map(
            |(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            }
        ),
        (arb_label(), any::<u64>(), arb_label(), arb_label()).prop_map(
            |(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id,
                correlation_seq,
                form_id,
                action_id,
            }
        ),
    ]
}

/// A frame-level sync state paired with a message that agrees with it:
/// the wire decoder rejects a `JournalHead` whose embedded sync_state
/// differs from the frame's (`sync_state mismatch`, id_wire decode), so
/// the two must be drawn together rather than independently.
fn arb_frame_sync_and_message() -> impl Strategy<Value = (SyncState, ThinMessage)> {
    (arb_sync_state(), arb_thin_message()).prop_map(|(frame_sync, msg)| {
        let msg = match msg {
            ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                ..
            } => ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                sync_state: frame_sync.wire(),
            },
            other => other,
        };
        (frame_sync, msg)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn thin_frame_encode_decode_round_trips_canonically(
        sender in arb_bytes32(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_and_msg in arb_frame_sync_and_message(),
    ) {
        let (sync_state, msg) = sync_and_msg;
        let encoded = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            qos,
            sync_state,
            &msg,
        )
        .unwrap();

        prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.recipient, None);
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
        prop_assert_eq!(&decoded, &msg);

        // Re-encoding the decoded message produces identical bytes.
        let reencoded = encode_thin_frame(
            frame.sender,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            meta.qos,
            meta.sync_state,
            &decoded,
        )
        .unwrap();
        prop_assert_eq!(encoded, reencoded);
    }

    #[test]
    fn bulk_backfill_qos_is_rejected_for_thin_profile(
        sender in arb_bytes32(),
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
    fn oversized_and_truncated_frames_fail_closed_without_panicking(
        extra in 1usize..64,
        fill in any::<u8>(),
        sender in arb_bytes32(),
        room_id in arb_label(),
    ) {
        let oversized = vec![fill; THIN_MAX_FRAME_BYTES + extra];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(oversized.len()))
        );

        let valid = encode_thin_frame(
            sender,
            1,
            1,
            1_000,
            QosTier::ControlCritical,
            SyncState::Live,
            &ThinMessage::UnsubscribeRoom { room_id },
        )
        .unwrap();

        // Any proper prefix must fail cleanly (never panic or decode as valid).
        let cut = valid.len() / 2;
        prop_assert!(decode_thin_frame(&valid[..cut]).is_err());

        // Appending trailing bytes must fail cleanly.
        let mut with_trailing = valid;
        with_trailing.push(0xFF);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());
    }
}
