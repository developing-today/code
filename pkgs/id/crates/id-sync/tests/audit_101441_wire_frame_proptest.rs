//! Property-based tests for `id_sync::wire_frame` and `id_sync::wire_frame::carrier`.
//!
//! Covers canonical `FrameV1` encode/decode round-trips, `FrameKind` and
//! `ErrorCode` mappings, duplicate/reserved extension errors, malformed/truncated/
//! trailing/oversized refusal paths, and all four carrier framing classes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
    carrier::{
        CarrierClass, IDBUNDLE_FRAME_ENTRY, IDBUNDLE_FRAME_MEDIA_TYPE, class_of, security_tier_of,
        unwrap, wrap,
    },
};
use proptest::prelude::*;

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        prop::array::uniform32(any::<u8>()),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..24)),
            0..4,
        ),
        prop::collection::vec(any::<u8>(), 0..96),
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
    fn wire_frame_encode_decode_canonical_roundtrip(frame in arb_frame()) {
        let encoded = frame.encode().unwrap();
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.encode().unwrap(), encoded);

        match FrameKind::from_wire(frame.kind) {
            Some(expected) => {
                prop_assert_eq!(expected.wire(), frame.kind);
                prop_assert_eq!(decoded.endpoint_kind(), Ok(expected));
            }
            None => {
                let err = decoded.endpoint_kind().unwrap_err();
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(frame.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn wire_frame_extension_lookup_and_reserved_rejection(
        mut frame in arb_frame(),
        ext_kind in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..16),
        val_b in prop::collection::vec(any::<u8>(), 0..16)
    ) {
        frame.extensions = vec![(ext_kind, val_a.clone())];
        prop_assert_eq!(frame.extension(ext_kind).unwrap(), Some(val_a.as_slice()));
        let other_kind = if ext_kind == u16::MAX { 1 } else { ext_kind + 1 };
        prop_assert_eq!(frame.extension(other_kind).unwrap(), None);

        frame.extensions.push((ext_kind, val_b));
        let dup_err = frame.extension(ext_kind).unwrap_err();
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
        prop_assert_eq!(dup_err.code(), ErrorCode::TruncatedFrame);

        frame.extensions = vec![(0, vec![1, 2, 3])];
        let reserved_err = frame.encode().unwrap_err();
        prop_assert_eq!(reserved_err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(reserved_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn wire_frame_refuses_bad_major_trailing_truncated_and_oversized(
        mut frame in arb_frame(),
        bad_major in any::<u16>().prop_filter("not schema major", |m| *m != SCHEMA_MAJOR),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        cut_ratio in 0usize..100usize
    ) {
        let encoded = frame.encode().unwrap();

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(trailing_err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);

        let cut = cut_ratio % encoded.len();
        let trunc_err = FrameV1::decode(&encoded[..cut]).unwrap_err();
        prop_assert!(matches!(trunc_err, FrameError::Truncated | FrameError::Malformed(_)));
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);

        frame.major = bad_major;
        let bad_major_bytes = postcard::to_allocvec(&frame).unwrap();
        let major_err = FrameV1::decode(&bad_major_bytes).unwrap_err();
        prop_assert_eq!(major_err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);

        let oversized_len = MAX_FRAME_BYTES + 1;
        let oversized = vec![0u8; oversized_len];
        let over_err = FrameV1::decode(&oversized).unwrap_err();
        prop_assert_eq!(over_err.clone(), FrameError::Oversized(oversized_len));
        prop_assert_eq!(over_err.code(), ErrorCode::OversizedFrame);
    }

    #[test]
    fn wire_frame_carriers_roundtrip_and_fail_closed(
        frame in arb_frame(),
        unknown_carrier in "[a-z0-9_-]{1,16}".prop_filter(
            "exclude registered carriers",
            |c| !matches!(c.as_str(), "quic" | "tor" | "wss" | "mqtt" | "rest" | "https-sse" | "email" | "idbundle")
        )
    ) {
        prop_assert_eq!(FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_FRAGMENTED, 0x07);
        prop_assert_eq!(IDBUNDLE_FRAME_ENTRY, "id-env/1/frame.bin");
        prop_assert_eq!(IDBUNDLE_FRAME_MEDIA_TYPE, "application/vnd.id-env.v1-frame");
        prop_assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(class_of("idbundle"), Some(CarrierClass::IdBundle));
        prop_assert_eq!(class_of(&unknown_carrier), None);
        prop_assert_eq!(security_tier_of("quic"), Some(3));
        prop_assert_eq!(security_tier_of("wss"), Some(2));
        prop_assert_eq!(security_tier_of("email"), Some(1));
        prop_assert_eq!(security_tier_of(&unknown_carrier), None);

        let encoded = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &encoded).unwrap();
            let unwrapped = unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &encoded);
        }

        let mut stream_unit = wrap(CarrierClass::Stream, &encoded).unwrap();
        stream_unit.push(0xAA);
        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &stream_unit),
            Err(FrameError::Trailing(1))
        );
        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &[0, 0, 1]),
            Err(FrameError::Truncated)
        );
        let huge_prefix = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &huge_prefix),
            Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
        );
        prop_assert!(matches!(
            unwrap(CarrierClass::Text, b"***invalid-base64***"),
            Err(FrameError::Malformed(_))
        ));
    }
}
