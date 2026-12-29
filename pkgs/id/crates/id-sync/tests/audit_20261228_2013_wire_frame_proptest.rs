#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::wire_frame`] (#5808
//! canonical postcard outer frame and carrier framings).

use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extension() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32))
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        proptest::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(arb_extension(), 0..6),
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

fn arb_carrier_class() -> impl Strategy<Value = CarrierClass> {
    prop_oneof![
        Just(CarrierClass::Stream),
        Just(CarrierClass::Message),
        Just(CarrierClass::Text),
        Just(CarrierClass::IdBundle),
    ]
}

proptest! {
    #[test]
    fn prop_frame_encode_decode_canonical_roundtrip(frame in arb_frame()) {
        let bytes = frame.encode().unwrap();
        prop_assert!(bytes.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &frame);
        // Re-encoding must be byte-identical.
        prop_assert_eq!(decoded.encode().unwrap(), bytes);
    }

    #[test]
    fn prop_frame_decode_rejects_trailing_and_truncated_bytes(
        frame in arb_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
        cut_frac in 0usize..100,
    ) {
        let bytes = frame.encode().unwrap();

        let mut with_trailing = bytes.clone();
        with_trailing.extend_from_slice(&extra);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(&err, &FrameError::Trailing(extra.len()));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        let cut = cut_frac % bytes.len();
        let trunc_err = FrameV1::decode(&bytes[..cut]).unwrap_err();
        prop_assert!(matches!(
            trunc_err,
            FrameError::Truncated | FrameError::Malformed(_)
        ));
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_frame_rejects_unsupported_major_and_reserved_extension(
        mut frame in arb_frame(),
        bad_major in any::<u16>().prop_filter("major != SCHEMA_MAJOR", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        frame.major = bad_major;
        let bytes = frame.encode().unwrap();
        let err = FrameV1::decode(&bytes).unwrap_err();
        prop_assert_eq!(&err, &FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        frame.major = SCHEMA_MAJOR;
        frame.extensions.push((0, ext_val));
        let ext_err = frame.encode().unwrap_err();
        prop_assert_eq!(&ext_err, &FrameError::ReservedExtension);
        prop_assert_eq!(ext_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_endpoint_kind_matches_v1_table(kind in any::<u16>()) {
        let frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind,
            flags: FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_FRAGMENTED,
            sender: [1u8; 32],
            recipient: None,
            stream_id: 0,
            sequence: 0,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload: Vec::new(),
        };
        match FrameKind::from_wire(kind) {
            Some(expected) => {
                prop_assert_eq!(expected.wire(), kind);
                prop_assert_eq!(frame.endpoint_kind().unwrap(), expected);
            }
            None => {
                let err = frame.endpoint_kind().unwrap_err();
                prop_assert_eq!(&err, &FrameError::UnknownKind(kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn prop_extension_lookup_handles_single_and_duplicate_keys(
        key in 1u16..=u16::MAX,
        val1 in prop::collection::vec(any::<u8>(), 0..16),
        val2 in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let mut frame = FrameV1 {
            major: SCHEMA_MAJOR,
            minor: 0,
            kind: FrameKind::Direct.wire(),
            flags: 0,
            sender: [2u8; 32],
            recipient: None,
            stream_id: 1,
            sequence: 1,
            timestamp_ms: 0,
            extensions: Vec::new(),
            payload: Vec::new(),
        };
        prop_assert_eq!(frame.extension(key).unwrap(), None);

        frame.extensions.push((key, val1.clone()));
        prop_assert_eq!(frame.extension(key).unwrap(), Some(val1.as_slice()));

        frame.extensions.push((key, val2));
        let dup_err = frame.extension(key).unwrap_err();
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
    }

    #[test]
    fn prop_carrier_wrap_unwrap_preserves_exact_frame_bytes(
        frame in arb_frame(),
        class in arb_carrier_class(),
    ) {
        let encoded = frame.encode().unwrap();
        let wrapped = wrap(class, &encoded).unwrap();
        let recovered = unwrap(class, &wrapped).unwrap();
        prop_assert_eq!(recovered, encoded);
    }

    #[test]
    fn prop_stream_carrier_rejects_mismatched_length_prefix(
        frame in arb_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = frame.encode().unwrap();
        let wrapped = wrap(CarrierClass::Stream, &encoded).unwrap();

        let mut trailing = wrapped.clone();
        trailing.extend_from_slice(&extra);
        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &trailing).unwrap_err(),
            FrameError::Trailing(extra.len())
        );

        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &wrapped[..wrapped.len() - 1]).unwrap_err(),
            FrameError::Truncated
        );
    }
}

#[test]
fn oversized_frame_rejected_on_encode_and_decode() {
    let huge = vec![0u8; MAX_FRAME_BYTES + 1];
    let decode_err = FrameV1::decode(&huge).unwrap_err();
    assert_eq!(decode_err, FrameError::Oversized(MAX_FRAME_BYTES + 1));
    assert_eq!(decode_err.code(), ErrorCode::OversizedFrame);

    let frame = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: [0u8; 32],
        recipient: None,
        stream_id: 0,
        sequence: 0,
        timestamp_ms: 0,
        extensions: Vec::new(),
        payload: huge,
    };
    let encode_err = frame.encode().unwrap_err();
    assert!(matches!(encode_err, FrameError::Oversized(_)));
    assert_eq!(encode_err.code(), ErrorCode::OversizedFrame);
}

#[test]
fn registered_carriers_and_security_tiers_fail_closed_for_unknown() {
    assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(class_of("tor"), Some(CarrierClass::Stream));
    assert_eq!(class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(class_of("mqtt"), Some(CarrierClass::Message));
    assert_eq!(class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(class_of("email"), Some(CarrierClass::Text));
    assert_eq!(class_of("idbundle"), Some(CarrierClass::IdBundle));
    assert_eq!(class_of("unknown-carrier"), None);

    assert_eq!(security_tier_of("quic"), Some(3));
    assert_eq!(security_tier_of("tor"), Some(3));
    assert_eq!(security_tier_of("wss"), Some(2));
    assert_eq!(security_tier_of("https-sse"), Some(2));
    assert_eq!(security_tier_of("email"), Some(1));
    assert_eq!(security_tier_of("idbundle"), Some(1));
    assert_eq!(security_tier_of("unknown-carrier"), None);
}
