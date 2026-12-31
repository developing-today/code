//! Property-based audit suite for `id_sync::thin_codec` (Run 1726).
//!
//! Covers canonical `encode_thin_frame` / `decode_thin_frame` round-trips across
//! `ThinMessage` variants, `QosTier` and `SyncState` preservation, `WireProfile::Thin`
//! and `InterestScope::SingleRoom` metadata binding, fail-closed rejection of
//! `QosTier::BulkBackfill`, oversized frames (`> THIN_MAX_FRAME_BYTES`), trailing bytes,
//! truncated prefixes, and arbitrary fuzzed byte slices.

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, THIN_MAX_LABEL_BYTES, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError,
    ThinMessage, decode_thin_frame, encode_thin_frame,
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

fn arb_id() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,16}"
}

fn arb_thin_message() -> impl Strategy<Value = ThinMessage> {
    let sub = (
        arb_id(),
        prop::option::of(prop::collection::vec(
            any::<u8>(),
            0..=THIN_MAX_RESUME_TOKEN_BYTES.min(32),
        )),
    )
        .prop_map(|(room_id, resume_token)| ThinMessage::SubscribeRoom {
            room_id,
            resume_token,
        });

    let unsub = arb_id().prop_map(|room_id| ThinMessage::UnsubscribeRoom { room_id });

    let snap = (
        arb_id(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(arb_id(), 0..=4),
        prop::collection::vec(any::<u8>(), 0..=24),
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

    let delta = (
        arb_id(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(arb_id(), 0..=3),
        prop::collection::vec(arb_id(), 0..=3),
        0_u8..=2_u8,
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

    let head = (arb_id(), any::<u64>(), any::<u64>(), 0_u8..=2_u8).prop_map(
        |(room_id, epoch, head_seq, sync_state)| ThinMessage::JournalHead {
            room_id,
            epoch,
            head_seq,
            sync_state,
        },
    );

    let confirm = (
        arb_id(),
        any::<u64>(),
        "[a-z0-9_-]{1,12}",
        "[a-z0-9_-]{1,12}",
    )
        .prop_map(
            |(room_id, correlation_seq, form_id, action_id)| ThinMessage::ConfirmAct {
                room_id,
                correlation_seq,
                form_id,
                action_id,
            },
        );

    prop_oneof![sub, unsub, snap, delta, head, confirm]
}

proptest! {
    #[test]
    fn thin_frame_roundtrip_is_lossless_and_canonical(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        msg in arb_thin_message(),
    ) {
        // Decode rejects a frame whose message-level sync_state byte
        // disagrees with the frame SyncState TLV: keep them in agreement.
        let msg = match msg {
            ThinMessage::PresenceDelta {
                room_id,
                epoch,
                seq,
                joined,
                left,
                ..
            } => ThinMessage::PresenceDelta {
                room_id,
                epoch,
                seq,
                joined,
                left,
                sync_state: sync_state.wire(),
            },
            ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                ..
            } => ThinMessage::JournalHead {
                room_id,
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            other => other,
        };
        let Ok(wire) = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg) else {
            return Err(TestCaseError::fail("valid ThinMessage must encode"));
        };
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        let Ok((frame, meta, decoded_msg)) = decode_thin_frame(&wire) else {
            return Err(TestCaseError::fail("encoded thin frame must decode"));
        };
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
        prop_assert_eq!(&decoded_msg, &msg);

        // Re-encoding the decoded message must be byte-identical.
        let Ok(reencoded) = encode_thin_frame(
            frame.sender,
            frame.stream_id,
            frame.sequence,
            frame.timestamp_ms,
            meta.qos,
            meta.sync_state,
            &decoded_msg,
        ) else {
            return Err(TestCaseError::fail("re-encoding decoded ThinMessage must succeed"));
        };
        prop_assert_eq!(reencoded, wire);
    }

    #[test]
    fn thin_frame_forbids_bulk_backfill_qos(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        sync_state in arb_sync_state(),
        room_id in arb_id(),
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
    fn thin_frame_rejects_trailing_bytes_and_truncation(
        sender in any::<[u8; 32]>(),
        room_id in arb_id(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let msg = ThinMessage::UnsubscribeRoom { room_id };
        let Ok(wire) = encode_thin_frame(
            sender,
            1,
            2,
            3,
            QosTier::ControlCritical,
            SyncState::Live,
            &msg,
        ) else {
            return Err(TestCaseError::fail("valid UnsubscribeRoom must encode"));
        };

        let mut with_trailing = wire.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(decode_thin_frame(&with_trailing).is_err());

        if wire.len() > 1 {
            let truncated = &wire[..wire.len() - 1];
            prop_assert!(decode_thin_frame(truncated).is_err());
        }
    }

    #[test]
    fn thin_frame_decoder_never_panics_on_arbitrary_bytes(
        bytes in prop::collection::vec(any::<u8>(), 0..=THIN_MAX_FRAME_BYTES + 32),
    ) {
        let res = decode_thin_frame(&bytes);
        if bytes.len() > THIN_MAX_FRAME_BYTES {
            prop_assert_eq!(res, Err(ThinCodecError::Oversized(bytes.len())));
        }
    }
}

#[test]
fn thin_frame_rejects_oversized_buffer_and_overlong_label() {
    let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
    assert_eq!(
        decode_thin_frame(&oversized),
        Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + 1))
    );

    let bad_confirm = ThinMessage::ConfirmAct {
        room_id: "room-1".to_owned(),
        correlation_seq: 1,
        form_id: "x".repeat(THIN_MAX_LABEL_BYTES + 1),
        action_id: "ok".to_owned(),
    };
    let res = encode_thin_frame(
        [0_u8; 32],
        1,
        1,
        1,
        QosTier::ControlCritical,
        SyncState::Live,
        &bad_confirm,
    );
    assert!(res.is_err());
}
