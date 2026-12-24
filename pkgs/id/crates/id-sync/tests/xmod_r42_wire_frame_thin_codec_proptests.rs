//! Cross-module property-based tests for `id_sync::wire_frame` and
//! `id_sync::thin_codec` (Run 42, `20261224-002957`, Refs #4406).
//!
//! Covers:
//! - `FrameV1` canonical encode/decode round-trip, reserved extension `0x0000`
//!   rejection, duplicate extension rejection, trailing-byte rejection, unsupported
//!   major rejection, and `FrameKind` wire bijectivity.
//! - `wire_frame::carrier::{wrap, unwrap}` exact byte preservation across all
//!   `CarrierClass` variants (`Stream`, `Message`, `Text`, `IdBundle`).
//! - `thin_codec::{encode_thin_frame, decode_thin_frame}` round-trip inside the
//!   1 KiB `THIN_MAX_FRAME_BYTES` budget, `BulkBackfill` QoS rejection, and
//!   oversized frame rejection.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::profile_negotiation::{QosTier, SyncState, WireProfile};
use id_sync::thin_codec::{
    THIN_MAX_FRAME_BYTES, ThinCodecError, ThinMessage, decode_thin_frame, encode_thin_frame,
};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn arb_frame_kind() -> impl Strategy<Value = FrameKind> {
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

fn arb_carrier_class() -> impl Strategy<Value = carrier::CarrierClass> {
    prop_oneof![
        Just(carrier::CarrierClass::Stream),
        Just(carrier::CarrierClass::Message),
        Just(carrier::CarrierClass::Text),
        Just(carrier::CarrierClass::IdBundle),
    ]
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn frame_v1_canonical_roundtrip_extensions_and_error_paths(
        kind in arb_frame_kind(),
        minor in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_type in 1_u16..=u16::MAX,
        ext_val in prop::collection::vec(any::<u8>(), 0..=32),
        payload in prop::collection::vec(any::<u8>(), 0..=256),
        bad_major in 2_u16..=100_u16,
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));
        prop_assert_eq!(FrameKind::from_wire(7), None);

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
            extensions: vec![(ext_type, ext_val.clone())],
            payload,
        };

        let encoded = frame.encode().unwrap();
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(decoded.clone(), frame.clone());
        prop_assert_eq!(decoded.endpoint_kind().unwrap(), kind);
        prop_assert_eq!(decoded.extension(ext_type).unwrap(), Some(ext_val.as_slice()));

        // Trailing bytes must fail with FrameError::Trailing.
        let mut with_trailing = encoded.clone();
        with_trailing.push(0xAA);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(1)));

        // Reserved extension type 0x0000 fails encode with ReservedExtension.
        let mut reserved = frame.clone();
        reserved.extensions.push((0, Vec::new()));
        prop_assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));

        // Duplicate extension type fails extension() lookup with Malformed.
        let mut dup = frame.clone();
        dup.extensions.push((ext_type, Vec::new()));
        prop_assert!(matches!(dup.extension(ext_type), Err(FrameError::Malformed(_))));

        // Unsupported major fails decode with UnsupportedMajor -> ErrorCode::UnsupportedVersion.
        let mut wrong_major = frame;
        wrong_major.major = bad_major;
        let bad_bytes = wrong_major.encode().unwrap();
        let err = FrameV1::decode(&bad_bytes).unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_thin_frame_bytes_exactly(
        class in arb_carrier_class(),
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        qos in arb_thin_qos(),
        sync_state in arb_sync_state(),
        room_id in "[a-z0-9_-]{1,16}",
        resume_token in prop::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
    ) {
        let msg = ThinMessage::SubscribeRoom {
            room_id: room_id.clone(),
            resume_token,
        };
        let wire = encode_thin_frame(sender, stream_id, sequence, timestamp_ms, qos, sync_state, &msg)
            .unwrap();
        prop_assert!(wire.len() <= THIN_MAX_FRAME_BYTES);

        // Wrap and unwrap across any CarrierClass must return identical bytes.
        let wrapped = carrier::wrap(class, &wire).unwrap();
        let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
        prop_assert_eq!(&unwrapped, &wire);

        // Decoded thin frame matches original metadata and payload.
        let (frame, meta, decoded_msg) = decode_thin_frame(&unwrapped).unwrap();
        prop_assert_eq!(frame.sender, sender);
        prop_assert_eq!(frame.stream_id, stream_id);
        prop_assert_eq!(frame.sequence, sequence);
        prop_assert_eq!(meta.profile, WireProfile::Thin);
        prop_assert_eq!(meta.qos, qos);
        prop_assert_eq!(meta.sync_state, sync_state);
        prop_assert_eq!(decoded_msg, msg.clone());

        // BulkBackfill QoS is forbidden on the Thin profile.
        prop_assert!(matches!(
            encode_thin_frame(
                sender,
                stream_id,
                sequence,
                timestamp_ms,
                QosTier::BulkBackfill,
                sync_state,
                &msg,
            ),
            Err(ThinCodecError::Invalid(_))
        ));

        // Oversized input (> THIN_MAX_FRAME_BYTES) fails before parsing.
        let oversized = vec![0u8; THIN_MAX_FRAME_BYTES + 1];
        prop_assert_eq!(
            decode_thin_frame(&oversized),
            Err(ThinCodecError::Oversized(THIN_MAX_FRAME_BYTES + 1))
        );
    }
}
