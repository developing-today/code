//! Property-based audit suite for `id_sync::wire_frame` (Run 135, seed `50314c4d79a974a4`).
//!
//! Covers canonical postcard encoding/decoding, reserved extension rejection,
//! major-version enforcement, truncation and trailing-byte rejection,
//! extension lookup uniqueness, and carrier wrap/unwrap round-trips across
//! `Stream`, `Message`, `Text`, and `IdBundle` carriers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
    carrier::{self, CarrierClass},
};
use proptest::prelude::*;

fn arb_extension() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=32))
}

fn arb_valid_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(arb_extension(), 0..=4),
        prop::collection::vec(any::<u8>(), 0..=128),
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
            )| FrameV1 {
                major: SCHEMA_MAJOR,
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
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_frame_v1_encode_decode_canonical_roundtrip(frame in arb_valid_frame()) {
        let encoded = frame.encode().expect("valid frame must encode");
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded).expect("canonical bytes must decode");
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded.encode().expect("decoded frame must re-encode");
        prop_assert_eq!(reencoded, encoded);

        match FrameKind::from_wire(frame.kind) {
            Some(expected) => {
                prop_assert_eq!(decoded.endpoint_kind(), Ok(expected));
                prop_assert_eq!(expected.wire(), frame.kind);
            }
            None => {
                let err = decoded.endpoint_kind().expect_err("unassigned kind must fail");
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(frame.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn prop_frame_v1_rejects_reserved_extension_and_bad_major(
        mut frame in arb_valid_frame(),
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        reserved_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let mut with_reserved = frame.clone();
        with_reserved.extensions.push((0u16, reserved_val));
        let err = with_reserved.encode().expect_err("extension 0x0000 must fail");
        prop_assert_eq!(err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        frame.major = bad_major;
        let encoded = frame.encode().expect("non-v1 major still serializes");
        let dec_err = FrameV1::decode(&encoded).expect_err("non-v1 major must fail decode");
        prop_assert_eq!(dec_err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(dec_err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn prop_frame_v1_decode_rejects_truncation_and_trailing_bytes(
        frame in arb_valid_frame(),
        cut_ratio in 0usize..100,
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let encoded = frame.encode().expect("valid frame must encode");
        let cut = (cut_ratio % encoded.len()).min(encoded.len().saturating_sub(1));
        let truncated_err = FrameV1::decode(&encoded[..cut]).expect_err("truncated bytes must fail");
        prop_assert_eq!(truncated_err.code(), ErrorCode::TruncatedFrame);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing).expect_err("trailing bytes must fail");
        prop_assert_eq!(trailing_err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_frame_v1_extension_lookup_unique_and_duplicate_detection(
        mut frame in arb_valid_frame(),
        k1 in 1u16..=30_000,
        k2 in 30_001u16..=60_000,
        absent in 60_001u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=16),
        v2 in prop::collection::vec(any::<u8>(), 0..=16),
        v1_dup in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions = vec![(k1, v1.clone()), (k2, v2.clone())];
        prop_assert_eq!(frame.extension(k1), Ok(Some(v1.as_slice())));
        prop_assert_eq!(frame.extension(k2), Ok(Some(v2.as_slice())));
        prop_assert_eq!(frame.extension(absent), Ok(None));

        frame.extensions.push((k1, v1_dup));
        let err = frame.extension(k1).expect_err("duplicate extension kind must fail");
        prop_assert!(matches!(err, FrameError::Malformed(_)));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_carrier_wrap_unwrap_identity_and_stream_bounds(
        frame in arb_valid_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..=16),
        over_delta in 1u32..=1024,
    ) {
        let encoded = frame.encode().expect("valid frame must encode");

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).expect("carrier wrap must succeed");
            let recovered = carrier::unwrap(class, &wrapped).expect("carrier unwrap must succeed");
            prop_assert_eq!(recovered, encoded.clone());
        }

        let stream_unit = carrier::wrap(CarrierClass::Stream, &encoded).expect("stream wrap");
        let short_len = stream_unit.len().saturating_sub(1);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_unit[..short_len]),
            Err(FrameError::Truncated)
        );

        let mut long_unit = stream_unit;
        long_unit.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &long_unit),
            Err(FrameError::Trailing(extra.len()))
        );

        let over_len = u32::try_from(MAX_FRAME_BYTES)
            .expect("MAX_FRAME_BYTES fits u32")
            .saturating_add(over_delta);
        let mut oversized_header = over_len.to_be_bytes().to_vec();
        oversized_header.extend_from_slice(&extra);
        let oversized_err = carrier::unwrap(CarrierClass::Stream, &oversized_header)
            .expect_err("oversized stream header must fail");
        prop_assert!(matches!(oversized_err, FrameError::Oversized(_)));
        prop_assert_eq!(oversized_err.code(), ErrorCode::OversizedFrame);
    }

    #[test]
    fn prop_carrier_registry_class_and_security_tier_invariants(
        unknown in "[a-z]{10,18}",
    ) {
        prop_assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("tor"), Some(CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("mqtt"), Some(CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("email"), Some(CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));

        prop_assert_eq!(carrier::security_tier_of("quic"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("tor"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("wss"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("mqtt"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("rest"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("email"), Some(1));
        prop_assert_eq!(carrier::security_tier_of("idbundle"), Some(1));

        prop_assert_eq!(carrier::class_of(&unknown), None);
        prop_assert_eq!(carrier::security_tier_of(&unknown), None);
    }
}
