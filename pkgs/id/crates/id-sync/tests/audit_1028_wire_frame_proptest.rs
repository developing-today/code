//! Property-based tests for `id_sync::wire_frame` (#4406, #25105).
//!
//! Covers canonical `FrameV1` encode/decode round-trips, extension lookup and
//! reserved-extension rejection, relay-vs-endpoint kind handling, truncation
//! and trailing-byte rejection, unsupported schema major rejection, and
//! `carrier` wrap/unwrap parity across Stream, Message, Text, and IdBundle.

use id_sync::wire_frame::carrier::{
    self, CarrierClass, IDBUNDLE_FRAME_ENTRY, IDBUNDLE_FRAME_MEDIA_TYPE,
};
use id_sync::wire_frame::{
    FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR,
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

fn arb_unique_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::btree_map(
        1_u16..=u16::MAX,
        prop::collection::vec(any::<u8>(), 0..=24),
        0..=4,
    )
    .prop_map(|entries| entries.into_iter().collect())
}

fn arb_valid_frame() -> impl Strategy<Value = (FrameKind, FrameV1)> {
    (
        arb_frame_kind(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_unique_extensions(),
        prop::collection::vec(any::<u8>(), 0..=128),
    )
        .prop_map(
            |(
                kind,
                minor,
                flags,
                sender,
                recipient,
                stream_id,
                sequence,
                timestamp_ms,
                extensions,
                payload,
            )| {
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
                    extensions,
                    payload,
                };
                (kind, frame)
            },
        )
}

proptest! {
    #[test]
    fn frame_v1_canonical_roundtrip_and_extension_lookup((kind, frame) in arb_valid_frame()) {
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 should encode"));
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("encoded FrameV1 should decode"));
        };
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));

        let Ok(reencoded) = decoded.encode() else {
            return Err(TestCaseError::fail("decoded FrameV1 should re-encode"));
        };
        prop_assert_eq!(reencoded, encoded);

        for (ext_kind, ext_val) in &frame.extensions {
            prop_assert_eq!(decoded.extension(*ext_kind), Ok(Some(ext_val.as_slice())));
        }

        // Known flag constants remain distinct single-bit masks.
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
        prop_assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_duplicate_extension_lookup(
        (_, mut frame) in arb_valid_frame(),
        reserved_payload in prop::collection::vec(any::<u8>(), 0..=16),
        dup_kind in 1_u16..=u16::MAX,
        dup_a in prop::collection::vec(any::<u8>(), 0..=8),
        dup_b in prop::collection::vec(any::<u8>(), 0..=8),
    ) {
        let mut with_reserved = frame.clone();
        with_reserved.extensions.push((0, reserved_payload));
        prop_assert_eq!(with_reserved.encode(), Err(FrameError::ReservedExtension));

        frame.extensions.retain(|(k, _)| *k != dup_kind);
        frame.extensions.push((dup_kind, dup_a));
        frame.extensions.push((dup_kind, dup_b));
        prop_assert!(matches!(frame.extension(dup_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn frame_v1_rejects_trailing_truncation_and_unsupported_major(
        (_, mut frame) in arb_valid_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        cut_ratio in 0_usize..100,
        bad_major in any::<u16>().prop_filter("major != SCHEMA_MAJOR", |m| *m != SCHEMA_MAJOR),
    ) {
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 should encode"));
        };

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            FrameV1::decode(&with_trailing),
            Err(FrameError::Trailing(trailing.len()))
        );

        let cut = (encoded.len().saturating_sub(1)).min(cut_ratio % encoded.len().max(1));
        prop_assert!(FrameV1::decode(&encoded[..cut]).is_err());

        frame.major = bad_major;
        let Ok(bad_major_bytes) = frame.encode() else {
            return Err(TestCaseError::fail("non-v1 FrameV1 still serializes"));
        };
        prop_assert_eq!(
            FrameV1::decode(&bad_major_bytes),
            Err(FrameError::UnsupportedMajor(bad_major))
        );
    }

    #[test]
    fn frame_v1_unknown_kind_is_relay_transparent_but_endpoint_refused(
        (_, mut frame) in arb_valid_frame(),
        unknown_kind in any::<u16>().prop_filter("unassigned wire kind", |k| FrameKind::from_wire(*k).is_none()),
    ) {
        frame.kind = unknown_kind;
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("frame with unknown kind should encode"));
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("relay decode should accept unknown kind"));
        };
        prop_assert_eq!(decoded.kind, unknown_kind);
        prop_assert_eq!(
            decoded.endpoint_kind(),
            Err(FrameError::UnknownKind(unknown_kind))
        );
    }

    #[test]
    fn carrier_wrap_unwrap_roundtrip_and_stream_framing_guards(
        (_, frame) in arb_valid_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..=12),
    ) {
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 should encode"));
        };

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let Ok(wrapped) = carrier::wrap(class, &encoded) else {
                return Err(TestCaseError::fail("carrier::wrap should succeed"));
            };
            let Ok(unwrapped) = carrier::unwrap(class, &wrapped) else {
                return Err(TestCaseError::fail("carrier::unwrap should succeed"));
            };
            prop_assert_eq!(unwrapped, encoded.clone());
        }

        // Stream framing guards: short prefix, truncated body, and trailing bytes.
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &encoded[..encoded.len().min(3)]),
            Err(FrameError::Truncated)
        );
        let Ok(stream_wrapped) = carrier::wrap(CarrierClass::Stream, &encoded) else {
            return Err(TestCaseError::fail("stream wrap should succeed"));
        };
        prop_assert_eq!(
            carrier::unwrap(
                CarrierClass::Stream,
                &stream_wrapped[..stream_wrapped.len().saturating_sub(1)]
            ),
            Err(FrameError::Truncated)
        );
        let mut with_extra = stream_wrapped;
        with_extra.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &with_extra),
            Err(FrameError::Trailing(extra.len()))
        );

        // Registered carrier metadata checks.
        prop_assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
        prop_assert_eq!(carrier::class_of("unknown-carrier"), None);
        prop_assert_eq!(carrier::security_tier_of("quic"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("wss"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
        prop_assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
        prop_assert!(!IDBUNDLE_FRAME_ENTRY.is_empty());
        prop_assert!(!IDBUNDLE_FRAME_MEDIA_TYPE.is_empty());
    }
}
