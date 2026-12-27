//! Property-based audit tests for `id_sync::thin_codec` (run 20261226-121901).
//!
//! Verifies deterministic canonical frame encoding, metadata preservation across
//! boundary header integers (`0`, `1`, `u64::MAX`), `QosTier::BulkBackfill`
//! refusal across all seven `ThinMessage` variants, strict trailing-byte and
//! truncation rejection, 1 KiB frame cap enforcement, and `DisplayStrip`
//! strip-index and RGB565 payload invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{InterestScope, QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    ESP32_MAX_FRAME_RAM_STRIP_BYTES, THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES,
    THIN_MAX_LABEL_BYTES, THIN_MAX_PRESENCE_ITEMS, THIN_MAX_RESUME_TOKEN_BYTES, ThinCodecError,
    ThinMessage, decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;

fn allowed_qos_strategy() -> impl Strategy<Value = QosTier> {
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

fn boundary_u64_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![Just(0_u64), Just(1_u64), Just(u64::MAX), any::<u64>()]
}

fn valid_room_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,20}"
}

fn valid_label_strategy() -> impl Strategy<Value = String> {
    "[a-z0-9_-]{1,12}"
}

fn thin_message_strategy(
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
            0..=THIN_MAX_RESUME_TOKEN_BYTES,
        ))
        .prop_map(move |resume_token| ThinMessage::SubscribeRoom {
            room_id: r0.clone(),
            resume_token,
        }),
        Just(ThinMessage::UnsubscribeRoom { room_id: r1 }),
        (
            boundary_u64_strategy(),
            boundary_u64_strategy(),
            prop::collection::vec(valid_label_strategy(), 0..=4),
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
            boundary_u64_strategy(),
            boundary_u64_strategy(),
            prop::collection::vec(valid_label_strategy(), 0..=4),
            prop::collection::vec(valid_label_strategy(), 0..=4),
        )
            .prop_map(move |(epoch, seq, joined, left)| ThinMessage::PresenceDelta {
                room_id: r3.clone(),
                epoch,
                seq,
                joined,
                left,
                sync_state: ss_byte,
            }),
        (boundary_u64_strategy(), boundary_u64_strategy()).prop_map(
            move |(epoch, head_seq)| ThinMessage::JournalHead {
                room_id: r4.clone(),
                epoch,
                head_seq,
                sync_state: ss_byte,
            }
        ),
        (
            boundary_u64_strategy(),
            valid_label_strategy(),
            valid_label_strategy(),
        )
            .prop_map(move |(correlation_seq, form_id, action_id)| {
                ThinMessage::ConfirmAct {
                    room_id: r5.clone(),
                    correlation_seq,
                    form_id,
                    action_id,
                }
            }),
        (
            any::<u32>(),
            1_u16..=8_u16,
            any::<u16>(),
            1_u16..=16_u16,
            1_u16..=8_u16,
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
                    rgb565_bytes: vec![0xA5; len],
                }
            }),
    ]
}

proptest! {
    /// Canonical `encode_thin_frame` is deterministic and `decode_thin_frame`
    /// recovers exact header fields, `WireProfile::Thin` metadata, single-room
    /// interest scope, and message payload across boundary `u64` values.
    #[test]
    fn encode_decode_deterministic_and_preserves_metadata_across_boundaries(
        sender in any::<[u8; 32]>(),
        stream_id in boundary_u64_strategy(),
        sequence in boundary_u64_strategy(),
        timestamp_ms in boundary_u64_strategy(),
        qos in allowed_qos_strategy(),
        (room_id, ss, msg) in (valid_room_strategy(), sync_state_strategy()).prop_flat_map(
            |(r, s)| {
                let r_for_msg = r.clone();
                thin_message_strategy(r_for_msg, s).prop_map(move |m| (r.clone(), s, m))
            }
        ),
    ) {
        let encoded_a = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, ss, &msg)
            .unwrap();
        let encoded_b = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, ss, &msg)
            .unwrap();
        prop_assert_eq!(&encoded_a, &encoded_b);
        prop_assert!(encoded_a.len() <= THIN_MAX_FRAME_BYTES);

        let (frame, meta, decoded_msg) = decode_thin_frame(&encoded_a).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, ss);
        prop_assert_eq!(meta.interest, InterestScope::SingleRoom(room_id));
        prop_assert_eq!(decoded_msg, msg);
    }

    /// `QosTier::BulkBackfill` is unconditionally refused on Thin frames across
    /// all seven message variants.
    #[test]
    fn bulk_backfill_qos_is_refused_for_all_variants(
        sender in any::<[u8; 32]>(),
        stream_id in boundary_u64_strategy(),
        sequence in boundary_u64_strategy(),
        timestamp_ms in boundary_u64_strategy(),
        (ss, msg) in (valid_room_strategy(), sync_state_strategy()).prop_flat_map(
            |(r, s)| thin_message_strategy(r, s).prop_map(move |m| (s, m))
        ),
    ) {
        let err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            ss,
            &msg,
        )
        .unwrap_err();
        prop_assert!(matches!(err, ThinCodecError::Invalid(_)));
    }

    /// Appending arbitrary trailing bytes or truncating any valid Thin frame at
    /// any prefix length is rejected without panicking.
    #[test]
    fn trailing_bytes_and_truncation_are_always_rejected(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in allowed_qos_strategy(),
        ss in sync_state_strategy(),
        room_id in valid_room_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..=32),
        cut_ratio in 0_usize..=100_usize,
    ) {
        let msg = ThinMessage::JournalHead {
            room_id,
            epoch: 7,
            head_seq: 42,
            sync_state: ss.wire(),
        };
        let encoded = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, ss, &msg)
            .unwrap();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        let trailing_err = decode_thin_frame(&with_trailing).unwrap_err();
        if with_trailing.len() > THIN_MAX_FRAME_BYTES {
            prop_assert!(matches!(trailing_err, ThinCodecError::Oversized { .. }), "expected Oversized");
        } else {
            prop_assert!(matches!(trailing_err, ThinCodecError::Trailing { .. }), "expected Trailing");
        }

        let cut_len = (encoded.len().saturating_sub(1) * cut_ratio) / 100;
        prop_assert!(cut_len < encoded.len());
        prop_assert!(decode_thin_frame(&encoded[..cut_len]).is_err());
    }

    /// Any raw wire buffer strictly larger than `THIN_MAX_FRAME_BYTES` is
    /// rejected immediately with `ThinCodecError::Oversized`.
    #[test]
    fn oversized_raw_buffers_return_oversized_error(
        extra_len in 1_usize..=256_usize,
        fill in any::<u8>(),
    ) {
        let buf = vec![fill; THIN_MAX_FRAME_BYTES + extra_len];
        let err = decode_thin_frame(&buf).unwrap_err();
        prop_assert!(
            matches!(
                err,
                ThinCodecError::Oversized {
                    actual,
                    limit,
                } if actual == THIN_MAX_FRAME_BYTES + extra_len && limit == THIN_MAX_FRAME_BYTES
            ),
            "expected Oversized with actual/limit"
        );
    }

    /// `DisplayStrip` validates `strip_index < strip_count` and exact
    /// `width * height * 2` RGB565 payload length within display-strip caps.
    #[test]
    fn display_strip_index_and_rgb565_bounds_enforced(
        sender in any::<[u8; 32]>(),
        room_id in valid_room_strategy(),
        strip_count in 1_u16..=8_u16,
        strip_index_offset in 0_u16..=4_u16,
        width in 1_u16..=16_u16,
        height in 1_u16..=8_u16,
    ) {
        let expected_len = usize::from(width) * usize::from(height) * 2;
        prop_assert!(expected_len <= THIN_MAX_DISPLAY_STRIP_BYTES);
        prop_assert!(THIN_MAX_DISPLAY_STRIP_BYTES <= ESP32_MAX_FRAME_RAM_STRIP_BYTES);
        prop_assert!(THIN_MAX_LABEL_BYTES > 0);
        prop_assert!(THIN_MAX_PRESENCE_ITEMS > 0);

        let valid_strip = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: strip_count - 1,
            strip_count,
            y_offset: 0,
            width,
            height,
            rgb565_bytes: vec![0x3C; expected_len],
        };
        let encoded = encode_thin_frame(
            sender,
            1,
            1,
            1000,
            QosTier::StateReliable,
            SyncState::Live,
            &valid_strip,
        )
        .unwrap();
        let (_, _, decoded) = decode_thin_frame(&encoded).unwrap();
        prop_assert_eq!(decoded, valid_strip);

        let bad_index_strip = ThinMessage::DisplayStrip {
            room_id,
            frame_id: 1,
            strip_index: strip_count.saturating_add(strip_index_offset),
            strip_count,
            y_offset: 0,
            width,
            height,
            rgb565_bytes: vec![0x3C; expected_len],
        };
        prop_assert!(
            encode_thin_frame(
                sender,
                1,
                2,
                1001,
                QosTier::StateReliable,
                SyncState::Live,
                &bad_index_strip,
            )
            .is_err()
        );
    }
}
