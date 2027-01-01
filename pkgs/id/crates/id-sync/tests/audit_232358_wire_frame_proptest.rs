#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit tests for `id_sync::wire_frame`.
//!
//! Run 187 (`Gemini`, `2026-12-29T23:23:58Z`, seed `64333f0f4a1ba727`).
//! Refs #21548, #5808.

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn valid_frame_strategy() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        prop::array::uniform32(any::<u8>()),
        proptest::option::of(prop::array::uniform32(any::<u8>())),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=24)),
            0..=4,
        ),
        prop::collection::vec(any::<u8>(), 0..=256),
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
    #[test]
    fn frame_v1_roundtrip_trailing_and_major_checks(
        frame in valid_frame_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
    ) {
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);

        // Trailing bytes are rejected with exact count and TruncatedFrame error code.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        // Truncating a valid frame never succeeds.
        if encoded.len() > 1 {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(FrameV1::decode(truncated).is_err());
        }

        // Unsupported major is rejected with UnsupportedVersion.
        let mut wrong_major = frame;
        wrong_major.major = bad_major;
        let bad_bytes = wrong_major.encode().unwrap();
        let major_err = FrameV1::decode(&bad_bytes).unwrap_err();
        prop_assert_eq!(major_err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn reserved_and_duplicate_extension_handling(
        mut frame in valid_frame_strategy(),
        ext_kind in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..=16),
        val_b in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Extension kind 0x0000 is reserved and refused by encode().
        let mut reserved = frame.clone();
        reserved.extensions.push((0, val_a.clone()));
        let err = reserved.encode().unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        // Single extension lookup succeeds; duplicate lookup fails with Malformed.
        frame.extensions.retain(|(k, _)| *k != ext_kind);
        prop_assert_eq!(frame.extension(ext_kind).unwrap(), None);

        frame.extensions.push((ext_kind, val_a.clone()));
        prop_assert_eq!(frame.extension(ext_kind).unwrap(), Some(val_a.as_slice()));

        frame.extensions.push((ext_kind, val_b));
        prop_assert!(matches!(frame.extension(ext_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn frame_kind_wire_bijection_and_unknown_endpoint_kind(
        mut frame in valid_frame_strategy(),
        wire_val in any::<u16>(),
    ) {
        frame.kind = wire_val;
        if wire_val <= 6 {
            let k = FrameKind::from_wire(wire_val).unwrap();
            prop_assert_eq!(k.wire(), wire_val);
            prop_assert_eq!(frame.endpoint_kind().unwrap(), k);
        } else {
            prop_assert_eq!(FrameKind::from_wire(wire_val), None);
            let err = frame.endpoint_kind().unwrap_err();
            prop_assert_eq!(err.clone(), FrameError::UnknownKind(wire_val));
            prop_assert_eq!(err.code(), ErrorCode::UnknownType);
        }
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_exact_frame_bytes(
        frame in valid_frame_strategy(),
    ) {
        let encoded = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let recovered = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(recovered, encoded.clone());
        }

        // Stream carrier rejects trailing bytes and truncated prefix.
        let mut stream_wrapped = carrier::wrap(CarrierClass::Stream, &encoded).unwrap();
        stream_wrapped.push(0xAA);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped).unwrap_err(),
            FrameError::Trailing(1)
        );
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &[0, 1, 2]).unwrap_err(),
            FrameError::Truncated
        );

        // Oversized length prefix is refused before allocation.
        let over_len = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
        let err = carrier::unwrap(CarrierClass::Stream, &over_len).unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::Oversized(MAX_FRAME_BYTES + 1));
        prop_assert_eq!(err.code(), ErrorCode::OversizedFrame);
    }
}
