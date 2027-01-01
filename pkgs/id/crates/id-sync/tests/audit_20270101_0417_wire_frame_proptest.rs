#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based tests for [`id_sync::wire_frame`].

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
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=16)),
            0..=4,
        ),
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
    #[test]
    fn frame_v1_canonical_round_trip_and_reencode(frame in arb_valid_frame()) {
        let encoded = frame.encode().expect("valid frame encodes");
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&encoded).expect("canonical frame decodes");
        prop_assert_eq!(&decoded, &frame);
        let reencoded = decoded.encode().expect("re-encode succeeds");
        prop_assert_eq!(reencoded, encoded);
    }

    #[test]
    fn frame_v1_rejects_truncation_and_trailing_bytes(
        frame in arb_valid_frame(),
        trunc_seed in any::<usize>(),
        extra in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let encoded = frame.encode().expect("valid frame encodes");

        // Any strict prefix fails decode.
        let cut = trunc_seed % encoded.len();
        prop_assert!(FrameV1::decode(&encoded[..cut]).is_err());

        // Appending trailing bytes yields FrameError::Trailing(extra.len()).
        let mut extended = encoded;
        extended.extend_from_slice(&extra);
        let err = FrameV1::decode(&extended).expect_err("trailing bytes must fail");
        prop_assert_eq!(err.clone(), FrameError::Trailing(extra.len()));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_rejects_unsupported_major_and_reserved_extension(
        mut frame in arb_valid_frame(),
        bad_major in any::<u16>().prop_filter("major != 1", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..=8),
    ) {
        frame.major = bad_major;
        let encoded = frame.encode().expect("encode allows arbitrary major");
        let err = FrameV1::decode(&encoded).expect_err("unsupported major must fail decode");
        prop_assert_eq!(err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        frame.major = SCHEMA_MAJOR;
        frame.extensions.push((0, ext_val));
        let ext_err = frame.encode().expect_err("extension 0x0000 is reserved");
        prop_assert_eq!(ext_err, FrameError::ReservedExtension);
    }

    #[test]
    fn frame_v1_extension_lookup_and_duplicate_rejection(
        mut frame in arb_valid_frame(),
        ext_type in 1u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=8),
        v2 in prop::collection::vec(any::<u8>(), 0..=8),
    ) {
        frame.extensions.clear();
        prop_assert_eq!(frame.extension(ext_type), Ok(None));

        frame.extensions.push((ext_type, v1.clone()));
        prop_assert_eq!(frame.extension(ext_type), Ok(Some(v1.as_slice())));

        frame.extensions.push((ext_type, v2));
        prop_assert!(matches!(
            frame.extension(ext_type),
            Err(FrameError::Malformed(_))
        ));
    }

    #[test]
    fn all_carrier_classes_round_trip_canonical_frame(
        frame in arb_valid_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = frame.encode().expect("valid frame encodes");
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).expect("carrier wrap succeeds");
            let recovered = carrier::unwrap(class, &wrapped).expect("carrier unwrap succeeds");
            prop_assert_eq!(recovered, encoded.clone());
        }

        // Stream carrier rejects truncated prefix and trailing bytes.
        let mut stream_wrapped =
            carrier::wrap(CarrierClass::Stream, &encoded).expect("stream wrap");
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped[..3]),
            Err(FrameError::Truncated)
        );
        stream_wrapped.extend_from_slice(&trailing);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped),
            Err(FrameError::Trailing(trailing.len()))
        );
    }
}

#[test]
fn frame_kind_and_carrier_registry_invariants() {
    let kinds = [
        (0, FrameKind::CapabilityNegotiation),
        (1, FrameKind::Handshake),
        (2, FrameKind::Direct),
        (3, FrameKind::Relayed),
        (4, FrameKind::Control),
        (5, FrameKind::Error),
        (6, FrameKind::Diagnostic),
    ];
    for (wire, kind) in kinds {
        assert_eq!(kind.wire(), wire);
        assert_eq!(FrameKind::from_wire(wire), Some(kind));
    }
    assert_eq!(FrameKind::from_wire(7), None);

    let unknown_frame = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: 99,
        flags: 0,
        sender: [0; 32],
        recipient: None,
        stream_id: 0,
        sequence: 0,
        timestamp_ms: 0,
        extensions: Vec::new(),
        payload: Vec::new(),
    };
    let err = unknown_frame
        .endpoint_kind()
        .expect_err("unassigned kind fails endpoint_kind");
    assert_eq!(err, FrameError::UnknownKind(99));
    assert_eq!(err.code(), ErrorCode::UnknownType);

    assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
    assert_eq!(carrier::class_of("unknown-carrier"), None);
    assert_eq!(carrier::security_tier_of("quic"), Some(3));
    assert_eq!(carrier::security_tier_of("wss"), Some(2));
    assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
    assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
}
