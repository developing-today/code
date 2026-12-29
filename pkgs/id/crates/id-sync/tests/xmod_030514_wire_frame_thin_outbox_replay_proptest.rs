#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Cross-module property-based tests for `wire_frame`, `thin_codec`,
//! `envelope_outbox`, and `replay` (`#4406`, `#20785`).
//!
//! Covers:
//! - `wire_frame`: `FrameV1` encode/decode round-trips with TLV extensions,
//!   panic-free decode of arbitrary byte slices, and `carrier::{wrap, unwrap}`
//!   round-trips across all 4 `CarrierClass` variants plus `class_of`/`security_tier_of`.
//! - `thin_codec`: `encode_thin_frame` / `decode_thin_frame` round-trips across
//!   `ThinMessage` variants, `THIN_MAX_FRAME_BYTES` ceiling, `BulkBackfill`
//!   rejection, and panic-free decode of arbitrary inputs.
//! - `envelope_outbox`: `Outbox::check_target` panic-free rejection of malformed
//!   target strings and retry/finished-entry bound constants.
//! - `replay`: `check_id` acceptance of valid identifiers and rejection of empty
//!   or path-traversal strings, plus `ALPN` contract check.

use id_sync::envelope_outbox::{MAX_ATTEMPTS, MAX_FINISHED_ENTRIES, Outbox, check_target};
use id_sync::profile_negotiation::{QosTier, SyncState};
use id_sync::replay;
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn frame_kind_strategy() -> impl Strategy<Value = FrameKind> {
    prop_oneof![
        Just(FrameKind::CapabilityNegotiation),
        Just(FrameKind::Handshake),
        Just(FrameKind::Direct),
        Just(FrameKind::Relayed),
        Just(FrameKind::Control),
        Just(FrameKind::Error),
        Just(FrameKind::Diagnostic),
    ]
}

fn thin_qos_strategy() -> impl Strategy<Value = QosTier> {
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

fn safe_label_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{1,15}"
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn wire_frame_round_trips_and_survives_all_carrier_classes(
        minor in any::<u16>(),
        kind in frame_kind_strategy(),
        flags in 0u8..=0x07,
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        tlv_val_a in prop::collection::vec(any::<u8>(), 0..32),
        tlv_val_b in prop::collection::vec(any::<u8>(), 0..32),
        payload in prop::collection::vec(any::<u8>(), 0..256),
    ) {
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor,
            kind: kind.wire(),
            flags,
            sender,
            recipient,
            stream_id,
            sequence,
            timestamp_ms,
            extensions: vec![(0x0010, tlv_val_a.clone()), (0x0020, tlv_val_b.clone())],
            payload,
        };

        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind().unwrap(), kind);
        prop_assert_eq!(decoded.extension(0x0010).unwrap(), Some(tlv_val_a.as_slice()));
        prop_assert_eq!(decoded.extension(0x0020).unwrap(), Some(tlv_val_b.as_slice()));
        prop_assert_eq!(decoded.extension(0x0030).unwrap(), None);

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(unwrapped, encoded.clone());
        }
    }

    #[test]
    fn wire_frame_and_thin_codec_decode_never_panic_on_arbitrary_bytes(
        raw in prop::collection::vec(any::<u8>(), 0..512),
    ) {
        let _ = FrameV1::decode(&raw);
        let _ = decode_thin_frame(&raw);
    }

    #[test]
    fn thin_codec_round_trips_valid_messages_and_forbids_bulk_backfill(
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in thin_qos_strategy(),
        sync_state in sync_state_strategy(),
        room_id in safe_label_strategy(),
        form_id in safe_label_strategy(),
        action_id in safe_label_strategy(),
        epoch in any::<u64>(),
        head_seq in any::<u64>(),
        resume in prop::option::of(prop::collection::vec(any::<u8>(), 1..16)),
    ) {
        let messages = vec![
            ThinMessage::SubscribeRoom {
                room_id: room_id.clone(),
                resume_token: resume,
            },
            ThinMessage::ConfirmAct {
                room_id: room_id.clone(),
                correlation_seq: sequence,
                form_id,
                action_id,
            },
            ThinMessage::JournalHead {
                room_id: room_id.clone(),
                epoch,
                head_seq,
                sync_state: sync_state.wire(),
            },
            ThinMessage::UnsubscribeRoom {
                room_id: room_id.clone(),
            },
        ];

        for msg in &messages {
            let encoded = encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                qos,
                sync_state,
                msg,
            )
            .unwrap();
            prop_assert!(encoded.len() <= THIN_MAX_FRAME_BYTES);

            let (frame, meta, decoded_msg) = decode_thin_frame(&encoded).unwrap();
            prop_assert_eq!(frame.sender, sender);
            prop_assert_eq!(frame.stream_id, stream_id);
            prop_assert_eq!(frame.sequence, sequence);
            prop_assert_eq!(frame.timestamp_ms, timestamp_ms);
            prop_assert_eq!(meta.qos, qos);
            prop_assert_eq!(meta.sync_state, sync_state);
            prop_assert_eq!(&decoded_msg, msg);
        }

        // BulkBackfill is explicitly forbidden on the Thin profile.
        let bulk_err = encode_thin_frame(
            sender,
            stream_id,
            sequence,
            timestamp_ms,
            QosTier::BulkBackfill,
            sync_state,
            &ThinMessage::UnsubscribeRoom { room_id },
        );
        prop_assert!(bulk_err.is_err());
    }

    #[test]
    fn outbox_check_target_and_replay_check_id_handle_untrusted_strings(
        valid_id in "[0-9a-f]{64}",
        bad_suffix in "[a-z0-9]{1,8}",
        arbitrary in ".{0,64}",
    ) {
        prop_assert!(replay::check_id(&valid_id).is_ok());
        prop_assert!(replay::check_id("").is_err());
        prop_assert!(replay::check_id(&format!("../{bad_suffix}")).is_err(), "expected match");
        prop_assert!(replay::check_id(&format!("{valid_id}/{bad_suffix}")).is_err(), "expected match");
        let _ = replay::check_id(&arbitrary);
        let _ = check_target(&arbitrary);
    }
}

#[test]
fn canonical_carrier_tables_and_constants_hold() {
    for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
        assert!(
            carrier::class_of(name).is_some(),
            "missing class for {name}"
        );
        assert!(
            carrier::security_tier_of(name).is_some(),
            "missing security tier for {name}"
        );
    }
    assert!(carrier::class_of("unknown-carrier").is_none());
    assert!(carrier::security_tier_of("unknown-carrier").is_none());
    assert_eq!(replay::ALPN, b"/id/replay/1");
    assert!(MAX_ATTEMPTS > 0);
    assert!(MAX_FINISHED_ENTRIES > 0);
}
