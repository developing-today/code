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
        any::<[u8; 32]>(),
        any::<Option<[u8; 32]>>(),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=32)),
            0..=6,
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn frame_kind_wire_roundtrip_and_unassigned_rejection(kind_raw in any::<u16>()) {
        if kind_raw <= 6 {
            let kind = FrameKind::from_wire(kind_raw).unwrap();
            prop_assert_eq!(kind.wire(), kind_raw);
        } else {
            prop_assert_eq!(FrameKind::from_wire(kind_raw), None);
        }
    }

    #[test]
    fn frame_v1_encode_decode_canonical_roundtrip(frame in arb_frame()) {
        let bytes = frame.encode().unwrap();
        prop_assert!(bytes.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.encode().unwrap(), bytes);

        match decoded.endpoint_kind() {
            Ok(kind) => prop_assert_eq!(kind.wire(), frame.kind),
            Err(err) => {
                prop_assert_eq!(&err, &FrameError::UnknownKind(frame.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
                prop_assert!(frame.kind > 6);
            }
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_unsupported_major(
        mut frame in arb_frame(),
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let mut with_reserved = frame.clone();
        with_reserved.extensions.push((0, ext_val));
        let err = with_reserved.encode().unwrap_err();
        prop_assert_eq!(&err, &FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        frame.major = bad_major;
        let wire = frame.encode().unwrap();
        let decode_err = FrameV1::decode(&wire).unwrap_err();
        prop_assert_eq!(&decode_err, &FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(decode_err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn frame_v1_rejects_trailing_and_truncated_bytes(
        frame in arb_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
        cut_seed in any::<usize>(),
    ) {
        let bytes = frame.encode().unwrap();

        let mut extended = bytes.clone();
        extended.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&extended).unwrap_err();
        prop_assert_eq!(&trailing_err, &FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);

        let cut = cut_seed % bytes.len();
        prop_assert!(FrameV1::decode(&bytes[..cut]).is_err());
    }

    #[test]
    fn frame_v1_extension_lookup_single_absent_and_duplicate(
        mut frame in arb_frame(),
        target_kind in 1u16..=u16::MAX,
        val1 in prop::collection::vec(any::<u8>(), 0..=24),
        val2 in prop::collection::vec(any::<u8>(), 0..=24),
    ) {
        frame.extensions.retain(|(k, _)| *k != target_kind);
        prop_assert_eq!(frame.extension(target_kind).unwrap(), None);

        frame.extensions.push((target_kind, val1.clone()));
        prop_assert_eq!(frame.extension(target_kind).unwrap(), Some(val1.as_slice()));

        frame.extensions.push((target_kind, val2));
        prop_assert!(matches!(frame.extension(target_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn carrier_wrap_unwrap_roundtrip_all_classes(
        frame in arb_frame(),
        extra_byte in any::<u8>(),
    ) {
        let bytes = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &bytes).unwrap();
            let unwrapped = unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(unwrapped, bytes.clone());
        }

        let stream_wrapped = wrap(CarrierClass::Stream, &bytes).unwrap();
        prop_assert_eq!(stream_wrapped.len(), bytes.len() + 4);
        prop_assert!(unwrap(CarrierClass::Stream, &stream_wrapped[..3]).is_err());
        let mut with_extra = stream_wrapped;
        with_extra.push(extra_byte);
        prop_assert!(matches!(
            unwrap(CarrierClass::Stream, &with_extra),
            Err(FrameError::Trailing(1))
        ));
    }

    #[test]
    fn carrier_registry_and_constants_invariants(
        unknown in "[a-z]{10,16}",
    ) {
        prop_assert_eq!(FLAG_COMPRESSED, 0x01);
        prop_assert_eq!(FLAG_ENCRYPTED, 0x02);
        prop_assert_eq!(FLAG_FRAGMENTED, 0x04);
        prop_assert!(!IDBUNDLE_FRAME_ENTRY.is_empty());
        prop_assert!(!IDBUNDLE_FRAME_MEDIA_TYPE.is_empty());

        prop_assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(class_of("tor"), Some(CarrierClass::Stream));
        prop_assert_eq!(class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(class_of("mqtt"), Some(CarrierClass::Message));
        prop_assert_eq!(class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(class_of("email"), Some(CarrierClass::Text));
        prop_assert_eq!(class_of("idbundle"), Some(CarrierClass::IdBundle));

        prop_assert_eq!(security_tier_of("quic"), Some(3));
        prop_assert_eq!(security_tier_of("tor"), Some(3));
        prop_assert_eq!(security_tier_of("wss"), Some(2));
        prop_assert_eq!(security_tier_of("mqtt"), Some(2));
        prop_assert_eq!(security_tier_of("rest"), Some(2));
        prop_assert_eq!(security_tier_of("https-sse"), Some(2));
        prop_assert_eq!(security_tier_of("email"), Some(1));
        prop_assert_eq!(security_tier_of("idbundle"), Some(1));

        prop_assert_eq!(class_of(&unknown), None);
        prop_assert_eq!(security_tier_of(&unknown), None);
    }
}
