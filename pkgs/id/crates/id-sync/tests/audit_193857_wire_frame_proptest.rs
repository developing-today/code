//! Property-based tests for `id_sync::wire_frame` (#5808, #21548).
//!
//! Producer audit batch: Run 207 (`id-sync-audit-193857-wire-frame-v1`).
//! Statically audited; awaits consumer compilation and execution.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR,
    carrier::{self, CarrierClass},
};
use proptest::prelude::*;

fn arb_extension() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=32))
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
        prop::collection::vec(arb_extension(), 0..=6),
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
    fn prop_frame_kind_wire_roundtrip(wire_val in any::<u16>()) {
        if wire_val <= 6 {
            let kind = FrameKind::from_wire(wire_val).expect("assigned v1 kind");
            prop_assert_eq!(kind.wire(), wire_val);
        } else {
            prop_assert!(FrameKind::from_wire(wire_val).is_none());
            let frame = FrameV1 {
                major: SCHEMA_MAJOR,
                minor: 0,
                kind: wire_val,
                flags: 0,
                sender: [0_u8; 32],
                recipient: None,
                stream_id: 0,
                sequence: 0,
                timestamp_ms: 0,
                extensions: Vec::new(),
                payload: Vec::new(),
            };
            let err = frame.endpoint_kind().unwrap_err();
            // By-ref compare: FrameError is Clone, not Copy (wire_frame.rs:110),
            // and code() borrows &self (wire_frame.rs:145), so err must survive.
            prop_assert_eq!(&err, &FrameError::UnknownKind(wire_val));
            prop_assert_eq!(err.code(), ErrorCode::UnknownType);
        }
    }

    #[test]
    fn prop_frame_v1_encode_decode_roundtrip(frame in arb_valid_frame()) {
        let encoded = frame.encode().expect("valid frame encodes");
        let decoded = FrameV1::decode(&encoded).expect("canonical frame decodes");
        prop_assert_eq!(&decoded, &frame);
        let reencoded = decoded.encode().expect("decoded frame re-encodes");
        prop_assert_eq!(reencoded, encoded);
    }

    #[test]
    fn prop_reserved_extension_zero_rejected(
        mut frame in arb_valid_frame(),
        val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.push((0, val));
        let err = frame.encode().unwrap_err();
        prop_assert_eq!(&err, &FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_unsupported_major_rejected_on_decode(
        mut frame in arb_valid_frame(),
        bad_major in any::<u16>().prop_filter("major != 1", |&m| m != SCHEMA_MAJOR),
    ) {
        frame.major = bad_major;
        let encoded = frame.encode().expect("encode allows non-v1 major under cap");
        let err = FrameV1::decode(&encoded).unwrap_err();
        prop_assert_eq!(&err, &FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn prop_trailing_and_truncated_bytes_rejected(
        frame in arb_valid_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..=32),
        cut_frac in 1_usize..=16_usize,
    ) {
        let encoded = frame.encode().expect("valid frame encodes");

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra);
        let trailing_err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(&trailing_err, &FrameError::Trailing(extra.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);

        let cut = cut_frac.min(encoded.len());
        let truncated = &encoded[..encoded.len() - cut];
        let trunc_err = FrameV1::decode(truncated).unwrap_err();
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn prop_extension_lookup_unique_and_duplicate(
        mut frame in arb_valid_frame(),
        key in 1_u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=16),
        v2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.retain(|(k, _)| *k != key);
        prop_assert_eq!(frame.extension(key), Ok(None));

        frame.extensions.push((key, v1.clone()));
        prop_assert_eq!(frame.extension(key), Ok(Some(v1.as_slice())));

        frame.extensions.push((key, v2));
        let err = frame.extension(key).unwrap_err();
        prop_assert!(matches!(err, FrameError::Malformed(_)));
    }

    #[test]
    fn prop_carrier_wrap_unwrap_roundtrip_all_classes(frame in arb_valid_frame()) {
        let bytes = frame.encode().expect("valid frame encodes");
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &bytes).expect("carrier wrap succeeds");
            let unwrapped = carrier::unwrap(class, &wrapped).expect("carrier unwrap succeeds");
            prop_assert_eq!(unwrapped, bytes.clone());
        }
    }

    #[test]
    fn prop_stream_carrier_length_mismatch_rejected(
        frame in arb_valid_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let bytes = frame.encode().expect("valid frame encodes");
        let wrapped = carrier::wrap(CarrierClass::Stream, &bytes).expect("stream wrap succeeds");

        let mut with_extra = wrapped.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &with_extra),
            Err(FrameError::Trailing(extra.len()))
        );

        let shortened = &wrapped[..wrapped.len() - 1];
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, shortened),
            Err(FrameError::Truncated)
        );
    }

    #[test]
    fn prop_unknown_carrier_name_fails_closed(
        name in "[a-z0-9_-]{1,20}".prop_filter(
            "exclude registered carriers",
            |s| !matches!(
                s.as_str(),
                "quic" | "tor" | "wss" | "mqtt" | "rest" | "https-sse" | "email" | "idbundle"
            )
        )
    ) {
        prop_assert_eq!(carrier::class_of(&name), None);
        prop_assert_eq!(carrier::security_tier_of(&name), None);
    }
}

#[test]
fn registered_carrier_classes_all_have_security_tiers() {
    for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
        assert!(
            carrier::class_of(name).is_some(),
            "missing class for {name}"
        );
        let tier = carrier::security_tier_of(name).expect("registered carrier has tier");
        assert!(
            (1..=3).contains(&tier),
            "tier out of range for {name}: {tier}"
        );
    }
    // Pin currently observed registry asymmetry: https-sse has a security tier (2)
    // but no CarrierClass mapping in class_of.
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
    assert_eq!(carrier::class_of("https-sse"), None);
}
