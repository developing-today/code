//! Run 61 property-based audit tests for `id_sync::wire_frame`.
//!
//! Verifies full `FrameV1` canonical encode/decode idempotence, byte-for-byte
//! carrier parity across all four `CarrierClass` variants (`Stream`, `Message`,
//! `Text`, `IdBundle`), stream/text boundary rejections, extension uniqueness
//! and reserved-kind `0x0000` refusal, `FrameKind` wire mapping, and
//! `FrameError::code()` invariants.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_valid_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        proptest::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        proptest::collection::vec(
            (
                1u16..=u16::MAX,
                proptest::collection::vec(any::<u8>(), 0..=32),
            ),
            0..=4,
        ),
        proptest::collection::vec(any::<u8>(), 0..=512),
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
                    kind,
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

    #[test]
    fn prop_frame_v1_canonical_round_trip_and_all_carrier_parity(frame in arb_valid_frame()) {
        let encoded = frame.encode().expect("valid frame encodes");
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded).expect("canonical bytes decode");
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.encode().unwrap(), encoded.clone());

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).expect("carrier wrap succeeds");
            let unwrapped = carrier::unwrap(class, &wrapped).expect("carrier unwrap succeeds");
            prop_assert_eq!(unwrapped, encoded.clone());
        }
    }

    #[test]
    fn prop_stream_carrier_rejects_short_truncated_trailing_and_oversized(
        frame in arb_valid_frame(),
        extra in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let encoded = frame.encode().unwrap();
        let wrapped = carrier::wrap(CarrierClass::Stream, &encoded).unwrap();

        // Trailing bytes after declared length -> FrameError::Trailing(extra.len()).
        let mut with_trailing = wrapped.clone();
        with_trailing.extend_from_slice(&extra);
        let err_trailing = carrier::unwrap(CarrierClass::Stream, &with_trailing).unwrap_err();
        prop_assert_eq!(err_trailing.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(err_trailing, FrameError::Trailing(extra.len()));

        // Truncated by 1 byte -> FrameError::Truncated.
        let truncated = &wrapped[..wrapped.len() - 1];
        let err_trunc = carrier::unwrap(CarrierClass::Stream, truncated).unwrap_err();
        prop_assert_eq!(err_trunc, FrameError::Truncated);

        // Declared length > MAX_FRAME_BYTES -> FrameError::Oversized.
        let over_len = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
        let err_over = carrier::unwrap(CarrierClass::Stream, &over_len.to_be_bytes()).unwrap_err();
        prop_assert_eq!(err_over.code(), ErrorCode::OversizedFrame);
        prop_assert_eq!(err_over, FrameError::Oversized(MAX_FRAME_BYTES + 1));
    }

    #[test]
    fn prop_reserved_extension_zero_and_duplicate_extension_lookup(
        mut frame in arb_valid_frame(),
        ext_kind in 1u16..=u16::MAX,
        val_a in proptest::collection::vec(any::<u8>(), 0..=16),
        val_b in proptest::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Unique extension lookup succeeds.
        frame.extensions = vec![(ext_kind, val_a.clone())];
        prop_assert_eq!(frame.extension(ext_kind).unwrap(), Some(val_a.as_slice()));
        let absent = if ext_kind == u16::MAX { 1 } else { ext_kind + 1 };
        prop_assert_eq!(frame.extension(absent).unwrap(), None);

        // Duplicate extension kind refuses lookup with Malformed.
        frame.extensions.push((ext_kind, val_b));
        prop_assert!(matches!(frame.extension(ext_kind), Err(FrameError::Malformed(_))), "expected Err(FrameError::Malformed)");

        // Extension kind 0x0000 refuses encode with ReservedExtension.
        frame.extensions = vec![(0, vec![1, 2, 3])];
        let err = frame.encode().unwrap_err();
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(err, FrameError::ReservedExtension);
    }

    #[test]
    fn prop_unsupported_major_and_unknown_endpoint_kind(
        mut frame in arb_valid_frame(),
        bad_major in (0u16..=u16::MAX).prop_filter("not major 1", |m| *m != SCHEMA_MAJOR),
        unknown_kind in 7u16..=u16::MAX,
    ) {
        // Relay decode accepts unknown kinds when major == 1, while endpoint_kind refuses.
        frame.kind = unknown_kind;
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        let err_kind = decoded.endpoint_kind().unwrap_err();
        prop_assert_eq!(err_kind.code(), ErrorCode::UnknownType);
        prop_assert_eq!(err_kind, FrameError::UnknownKind(unknown_kind));

        // Unsupported major refuses decode with UnsupportedMajor.
        frame.major = bad_major;
        let bad_major_bytes = frame.encode().unwrap();
        let err_major = FrameV1::decode(&bad_major_bytes).unwrap_err();
        prop_assert_eq!(err_major.code(), ErrorCode::UnsupportedVersion);
        prop_assert_eq!(err_major, FrameError::UnsupportedMajor(bad_major));
    }
}

#[test]
fn frame_kind_wire_table_and_carrier_registry_invariants() {
    for wire in 0u16..=6 {
        let kind = FrameKind::from_wire(wire).expect("assigned v1 wire kind");
        assert_eq!(kind.wire(), wire);
    }
    assert!(FrameKind::from_wire(7).is_none());

    assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("tor"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("mqtt"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("email"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
    // Pin documented registry asymmetry: https-sse has security tier 2 but no carrier class yet.
    assert_eq!(carrier::class_of("https-sse"), None);
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
    assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
}
