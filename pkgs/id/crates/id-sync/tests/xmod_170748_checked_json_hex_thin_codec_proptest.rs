//! Cross-module property-based tests for `checked_json`, `hex`, and `thin_codec`
//! (#8794, #4406, #27689).
//!
//! Producer batch `20261222-170748` (seed `5432332a3f34985461d190e2aa1383066d44164cc2f682a61201f6ed3d3171d0`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/checked_json.rs"]
#[allow(dead_code)]
mod checked_json;

#[path = "../src/hex.rs"]
#[allow(dead_code)]
mod hex;

use ed25519_dalek::SigningKey;
use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_DISPLAY_STRIP_BYTES, THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage,
    decode_thin_frame, encode_thin_frame,
};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UniquePayload {
    id: String,
    counter: u64,
    wide: u128,
}

fn valid_room_id() -> impl Strategy<Value = String> {
    "[a-z0-9][a-z0-9_-]{0,20}"
}

fn valid_label() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_-]{1,16}"
}

fn allowed_thin_qos() -> impl Strategy<Value = QosTier> {
    prop_oneof![
        Just(QosTier::ControlCritical),
        Just(QosTier::StateReliable),
        Just(QosTier::PresenceBestEffort),
    ]
}

fn any_sync_state() -> impl Strategy<Value = SyncState> {
    prop_oneof![
        Just(SyncState::Live),
        Just(SyncState::Stale),
        Just(SyncState::OfflineAuthored),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn hex_roundtrip_canonical_gate_and_ed25519_normalize(
        raw in any::<[u8; 32]>(),
        seed in any::<[u8; 32]>(),
    ) {
        let lower = hex::hex_encode(&raw);
        prop_assert_eq!(lower.len(), 64);
        prop_assert!(lower.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        prop_assert_eq!(hex::hex_to_array::<32>(&lower), Some(raw));
        prop_assert_eq!(hex::hex_to_array::<32>(&lower.to_ascii_uppercase()), Some(raw));

        // Leading '+' sign or truncated/extended strings must be rejected (#2517).
        let plus_prefixed = format!("+{}", &lower[1..]);
        prop_assert_eq!(hex::hex_to_array::<32>(&plus_prefixed), None);
        prop_assert_eq!(hex::hex_to_array::<32>(&lower[..63]), None);
        prop_assert_eq!(hex::hex_to_array::<32>(&format!("{lower}00")), None);

        // Any genuine Ed25519 verifying key normalizes to lowercase hex regardless of case/whitespace.
        let vk = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let vk_hex = hex::hex_encode(&vk);
        let messy = format!("  {} \n", vk_hex.to_ascii_uppercase());
        prop_assert_eq!(hex::normalize_key(&messy).expect("valid Ed25519 key"), vk_hex);
    }

    #[test]
    fn checked_json_unique_keys_and_duplicate_rejection(
        id in valid_label(),
        counter in any::<u64>(),
        wide in any::<u128>(),
        dup_counter in any::<u64>(),
    ) {
        let payload = UniquePayload {
            id: id.clone(),
            counter,
            wide,
        };
        let encoded = serde_json::to_vec(&payload).expect("serialize UniquePayload");
        let decoded: UniquePayload =
            checked_json::from_slice_unique(&encoded).expect("unique keys decode cleanly");
        prop_assert_eq!(decoded, payload);

        // Duplicating a top-level key must fail closed rather than silently last-wins.
        let dup_json = format!(
            r#"{{"id":"{id}","counter":{counter},"counter":{dup_counter},"wide":{wide}}}"#
        );
        prop_assert!(checked_json::from_slice_unique::<UniquePayload>(dup_json.as_bytes()).is_err());
    }

    #[test]
    fn thin_codec_roundtrip_and_qos_bounds(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in allowed_thin_qos(),
        sync_state in any_sync_state(),
        room_id in valid_room_id(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        form_id in valid_label(),
        action_id in valid_label(),
        resume in prop::collection::vec(any::<u8>(), 0..32),
    ) {
        let msgs = [
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: Some(resume.clone()),
            },
            ThinMessage::UnsubscribeRoom {
                room_id: room_id.clone(),
            },
            ThinMessage::JournalHead {
                room_id: room_id.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id,
                action_id,
            },
        ];

        for msg in &msgs {
            let wire = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, msg)
                .expect("valid ThinMessage encodes");
            prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);
            let (frame, meta, decoded) = decode_thin_frame(&wire).expect("encoded thin frame decodes");
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(meta.profile, WireProfile::Thin);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded, msg);

            // BulkBackfill QoS is always forbidden on Thin profile.
            let bulk_err = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::BulkBackfill,
                sync_state,
                msg,
            );
            prop_assert!(matches!(bulk_err, Err(ThinCodecError::Invalid(_))));
        }

        // Pre-parse oversized frame guard rejects > THIN_MAX_FRAME_BYTES immediately.
        let oversized = vec![0_u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
    }

    #[test]
    fn thin_codec_display_strip_dimension_and_byte_guards(
        room_id in valid_room_id(),
        width in 1_u16..32_u16,
        height in 1_u16..24_u16,
        strip_count in 1_u16..16_u16,
    ) {
        let byte_len = usize::from(width) * usize::from(height) * 2;
        let strip = ThinMessage::DisplayStrip {
            room_id: room_id.clone(),
            frame_id: 1,
            strip_index: 0,
            strip_count,
            y_offset: 0,
            width,
            height,
            rgb565_bytes: vec![0x5A; byte_len],
        };
        if byte_len > THIN_MAX_DISPLAY_STRIP_BYTES {
            prop_assert_eq!(strip.validate(), Err(id_wire::ThinWireError::Oversized(byte_len)));
        } else {
            prop_assert!(strip.validate().is_ok());
            // Mismatched RGB565 length must fail validation.
            let mut bad_len = strip.clone();
            if let ThinMessage::DisplayStrip { ref mut rgb565_bytes, .. } = bad_len {
                rgb565_bytes.pop();
            }
            prop_assert!(matches!(bad_len.validate(), Err(id_wire::ThinWireError::Invalid(_))));

            // strip_index >= strip_count must fail validation.
            let mut bad_idx = strip;
            if let ThinMessage::DisplayStrip { ref mut strip_index, .. } = bad_idx {
                *strip_index = strip_count;
            }
            prop_assert!(matches!(bad_idx.validate(), Err(id_wire::ThinWireError::Invalid(_))));
        }
    }
}
