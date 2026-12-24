//! Property-based tests for `wire_frame` and `wire_frame::carrier` (`id-sync`).
//!
//! Run 34 (2026-12-23T16:13:08Z / 2026-12-23T10:13:08-06:00, Rank 4 `5f5a34e2851431b5`
//! promoted after Rank 3 `dht_directory_and_world_dht_index` audited as feature-gated
//! behind `#[cfg(feature = "dht")]`).
//! Refs #4406.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::carrier::{
    CarrierClass, class_of, security_tier_of, unwrap as carrier_unwrap, wrap as carrier_wrap,
};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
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

fn arb_carrier_class() -> impl Strategy<Value = CarrierClass> {
    prop_oneof![
        Just(CarrierClass::Stream),
        Just(CarrierClass::Message),
        Just(CarrierClass::Text),
        Just(CarrierClass::IdBundle),
    ]
}

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32)),
        0..6,
    )
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        arb_frame_kind(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_extensions(),
        prop::collection::vec(any::<u8>(), 0..256),
    )
        .prop_map(
            |(
                minor,
                kind,
                flags,
                sender,
                recipient,
                stream_id,
                sequence,
                timestamp_ms,
                extensions,
                payload,
            )| {
                FrameV1 {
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
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `FrameKind::wire` and `FrameKind::from_wire` form an exact bijection over 0..=6
    /// and return `None` for all unassigned wire discriminators.
    #[test]
    fn frame_kind_wire_bijection_and_unknown_rejection(
        kind in arb_frame_kind(),
        unknown_kind in 7_u16..=u16::MAX,
    ) {
        prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));
        prop_assert_eq!(FrameKind::from_wire(unknown_kind), None);
    }

    /// Valid `FrameV1` values encode canonically, decode back identically, and
    /// preserve `endpoint_kind` and `extension` lookups.
    #[test]
    fn frame_v1_canonical_encode_decode_roundtrip(frame in arb_frame()) {
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.endpoint_kind().unwrap().wire(), frame.kind);

        // Re-encoding a decoded frame produces byte-identical canonical bytes.
        let reencoded = decoded.encode().unwrap();
        prop_assert_eq!(reencoded, encoded);

        // First occurrence of every non-reserved extension is retrievable.
        if let Some((ext_id, _)) = frame.extensions.first() {
            let found = decoded.extension(*ext_id).unwrap();
            prop_assert!(found.is_some());
        }
        // Reserved extension 0x0000 can never be present in a decoded
        // frame (encode rejects it, wire_frame.rs `encode`), so a lookup
        // finds nothing: `extension` returns Ok(None), not an error.
        prop_assert_eq!(decoded.extension(0x0000), Ok(None));
    }

    /// Trailing bytes, truncated prefixes, unsupported schema major, unknown endpoint kind,
    /// and reserved extension 0x0000 all fail closed with their expected `FrameError` / `ErrorCode`.
    #[test]
    fn frame_v1_rejects_trailing_truncation_major_reserved_and_unknown_kind(
        mut frame in arb_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
        bad_major in 2_u16..=u16::MAX,
        unknown_kind in 7_u16..=u16::MAX,
    ) {
        let encoded = frame.encode().unwrap();

        // Trailing bytes rejected.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            FrameV1::decode(&with_trailing),
            Err(FrameError::Trailing(n)) if n == extra.len()
        ));

        // Truncation of non-empty prefix rejected.
        let cut = encoded.len().saturating_sub(1);
        prop_assert!(FrameV1::decode(&encoded[..cut]).is_err());

        // Unsupported major is rejected on decode (production
        // wire_frame.rs validates `major` in `decode`, not `encode`).
        let mut wrong_major = frame.clone();
        wrong_major.major = bad_major;
        let major_bytes = wrong_major.encode().expect("encode does not gate major");
        let err_major = FrameV1::decode(&major_bytes).unwrap_err();
        prop_assert!(matches!(err_major, FrameError::UnsupportedMajor(m) if m == bad_major));
        prop_assert_eq!(err_major.code(), ErrorCode::UnsupportedVersion);

        // Reserved extension 0x0000 rejected on encode.
        let mut reserved_ext = frame.clone();
        reserved_ext.extensions.push((0x0000, vec![1, 2, 3]));
        prop_assert!(matches!(
            reserved_ext.encode(),
            Err(FrameError::ReservedExtension)
        ));

        // Unknown kind passes relay decode, then fails endpoint_kind() with UnknownType.
        frame.kind = unknown_kind;
        let relay_bytes = frame.encode().unwrap();
        let relay_decoded = FrameV1::decode(&relay_bytes).unwrap();
        let err_kind = relay_decoded.endpoint_kind().unwrap_err();
        prop_assert!(matches!(err_kind, FrameError::UnknownKind(k) if k == unknown_kind));
        prop_assert_eq!(err_kind.code(), ErrorCode::UnknownType);
    }

    /// `wire_frame::carrier::{wrap, unwrap}` round-trips encoded `FrameV1` bytes identically
    /// across all four `CarrierClass` variants (`Stream`, `Message`, `Text`, `IdBundle`),
    /// and rejects truncated Stream units and non-base64url Text units.
    #[test]
    fn carrier_wrap_unwrap_roundtrip_and_corruption_rejection(
        frame in arb_frame(),
        class in arb_carrier_class(),
    ) {
        let frame_bytes = frame.encode().unwrap();
        let wrapped = carrier_wrap(class, &frame_bytes).unwrap();
        let unwrapped = carrier_unwrap(class, &wrapped).unwrap();
        prop_assert_eq!(&unwrapped, &frame_bytes);
        prop_assert_eq!(FrameV1::decode(&unwrapped).unwrap(), frame);

        // Truncated Stream unit must fail closed.
        if class == CarrierClass::Stream && wrapped.len() > 1 {
            prop_assert!(carrier_unwrap(CarrierClass::Stream, &wrapped[..wrapped.len() - 1]).is_err());
        }
        // Invalid base64url padding/characters must fail closed on Text carrier.
        if class == CarrierClass::Text {
            let mut bad_text = wrapped;
            bad_text.push(b'=');
            prop_assert!(carrier_unwrap(CarrierClass::Text, &bad_text).is_err());
        }
    }

    /// Registered carrier names map to known classes and security tiers (1..=3),
    /// while arbitrary unregistered carrier strings fail closed with `None`.
    #[test]
    fn carrier_registry_lookup_fails_closed_for_unknown_names(
        unknown in "unknown-[a-z0-9]{1,16}",
    ) {
        prop_assert_eq!(class_of(&unknown), None);
        prop_assert_eq!(security_tier_of(&unknown), None);

        for (name, expected_class, expected_tier) in [
            ("quic", CarrierClass::Stream, 3_u8),
            ("tor", CarrierClass::Stream, 3_u8),
            ("wss", CarrierClass::Message, 2_u8),
            ("mqtt", CarrierClass::Message, 2_u8),
            ("rest", CarrierClass::Text, 2_u8),
            ("email", CarrierClass::Text, 1_u8),
            ("idbundle", CarrierClass::IdBundle, 1_u8),
        ] {
            prop_assert_eq!(class_of(name), Some(expected_class));
            prop_assert_eq!(security_tier_of(name), Some(expected_tier));
        }
        prop_assert_eq!(security_tier_of("https-sse"), Some(2));
    }
}
