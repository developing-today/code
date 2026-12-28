//! Property-based tests for `wire_frame` canonical encoding, error paths, and carrier framings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32)),
        0..6,
    )
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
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
    fn frame_kind_wire_roundtrip_and_unassigned_rejection(raw in any::<u16>()) {
        match FrameKind::from_wire(raw) {
            Some(kind) => {
                prop_assert!(raw <= 6);
                prop_assert_eq!(kind.wire(), raw);
            }
            None => {
                prop_assert!(raw >= 7);
            }
        }
    }

    #[test]
    fn frame_v1_canonical_roundtrip_and_carrier_preservation(frame in arb_frame()) {
        let encoded = frame.encode().expect("valid frame encodes");
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded).expect("canonical bytes decode");
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded.encode().expect("re-encode succeeds");
        prop_assert_eq!(&reencoded, &encoded);

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &encoded).expect("carrier wrap succeeds");
            let unwrapped = unwrap(class, &wrapped).expect("carrier unwrap succeeds");
            prop_assert_eq!(&unwrapped, &encoded);
        }

        match frame.endpoint_kind() {
            Ok(kind) => prop_assert_eq!(kind.wire(), frame.kind),
            Err(err) => {
                prop_assert_eq!(&err, &FrameError::UnknownKind(frame.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn frame_v1_rejects_trailing_bytes_and_truncation(
        frame in arb_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = frame.encode().expect("valid frame encodes");

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(&err, &FrameError::Trailing(trailing.len()));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        let truncated = &encoded[..encoded.len() - 1];
        let trunc_err = FrameV1::decode(truncated).unwrap_err();
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_rejects_non_v1_major_and_reserved_extension(
        mut frame in arb_frame(),
        bad_major in any::<u16>().prop_filter("major != 1", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        frame.major = bad_major;
        let encoded = frame.encode().expect("encode does not gate major");
        let err = FrameV1::decode(&encoded).unwrap_err();
        prop_assert_eq!(&err, &FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        frame.major = SCHEMA_MAJOR;
        frame.extensions.push((0, ext_val));
        let res_err = frame.encode().unwrap_err();
        prop_assert_eq!(&res_err, &FrameError::ReservedExtension);
        prop_assert_eq!(res_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_extension_lookup_enforces_uniqueness(
        mut frame in arb_frame(),
        target_kind in 1_u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..16),
        v2 in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        frame.extensions.retain(|(k, _)| *k != target_kind);
        prop_assert_eq!(frame.extension(target_kind).expect("absent ok"), None);

        frame.extensions.push((target_kind, v1.clone()));
        prop_assert_eq!(
            frame.extension(target_kind).expect("single ok"),
            Some(v1.as_slice())
        );

        frame.extensions.push((target_kind, v2));
        let dup_err = frame.extension(target_kind).unwrap_err();
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
    }
}

#[test]
fn wire_frame_boundaries_and_carrier_registry_fail_closed() {
    assert_eq!(FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_FRAGMENTED, 0x07);

    let oversized = vec![0_u8; MAX_FRAME_BYTES + 1];
    let err = FrameV1::decode(&oversized).unwrap_err();
    assert_eq!(err, FrameError::Oversized(MAX_FRAME_BYTES + 1));
    assert_eq!(err.code(), ErrorCode::OversizedFrame);

    let wrap_err = wrap(CarrierClass::Message, &oversized).unwrap_err();
    assert_eq!(wrap_err, FrameError::Oversized(MAX_FRAME_BYTES + 1));

    assert_eq!(
        unwrap(CarrierClass::Stream, &[0_u8, 0, 1]),
        Err(FrameError::Truncated)
    );
    let bad_len = u32::try_from(MAX_FRAME_BYTES + 1).expect("fits u32");
    assert_eq!(
        unwrap(CarrierClass::Stream, &bad_len.to_be_bytes()),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );

    assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(class_of("tor"), Some(CarrierClass::Stream));
    assert_eq!(class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(class_of("mqtt"), Some(CarrierClass::Message));
    assert_eq!(class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(class_of("email"), Some(CarrierClass::Text));
    assert_eq!(class_of("idbundle"), Some(CarrierClass::IdBundle));
    assert_eq!(class_of("unknown-carrier"), None);

    assert_eq!(security_tier_of("quic"), Some(3));
    assert_eq!(security_tier_of("https-sse"), Some(2));
    assert_eq!(security_tier_of("idbundle"), Some(1));
    assert_eq!(security_tier_of("unknown-carrier"), None);
}
