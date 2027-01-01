#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based audit tests for `id_sync::wire_frame` (Run 177).
//!
//! Covers canonical postcard `FrameV1::encode`/`decode` round-trips, refusal of
//! `ReservedExtension`, `UnsupportedMajor`, `Truncated`, `Trailing`, and
//! `Oversized` frames, `FrameKind` wire bijection, duplicate extension refusal,
//! `FrameError::code` mapping, and `carrier::{wrap, unwrap, class_of, security_tier_of}`
//! parity across `Stream`, `Message`, `Text`, and `IdBundle`.
//!
//! Refs #5808, #21548, #4406.

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
    carrier::{self, CarrierClass},
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=32)),
        0..=6,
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

#[test]
fn frame_kind_and_error_code_mappings_are_consistent() {
    let all_kinds = [
        FrameKind::CapabilityNegotiation,
        FrameKind::Handshake,
        FrameKind::Direct,
        FrameKind::Relayed,
        FrameKind::Control,
        FrameKind::Error,
        FrameKind::Diagnostic,
    ];
    for (idx, kind) in all_kinds.iter().enumerate() {
        let wire = kind.wire();
        assert_eq!(usize::from(wire), idx);
        assert_eq!(FrameKind::from_wire(wire), Some(*kind));
    }
    assert_eq!(FrameKind::from_wire(7), None);

    assert_eq!(FLAG_COMPRESSED, 0x01);
    assert_eq!(FLAG_ENCRYPTED, 0x02);
    assert_eq!(FLAG_FRAGMENTED, 0x04);

    assert_eq!(FrameError::Oversized(1).code(), ErrorCode::OversizedFrame);
    assert_eq!(
        FrameError::OversizedCarrier {
            length: 2,
            limit: 1
        }
        .code(),
        ErrorCode::OversizedFrame
    );
    assert_eq!(
        FrameError::UnsupportedMajor(2).code(),
        ErrorCode::UnsupportedVersion
    );
    assert_eq!(FrameError::UnknownKind(99).code(), ErrorCode::UnknownType);
    assert_eq!(FrameError::Truncated.code(), ErrorCode::TruncatedFrame);
    assert_eq!(FrameError::Trailing(1).code(), ErrorCode::TruncatedFrame);
    assert_eq!(FrameError::NonCanonical.code(), ErrorCode::TruncatedFrame);
    assert_eq!(
        FrameError::Malformed("x".to_owned()).code(),
        ErrorCode::TruncatedFrame
    );
    assert_eq!(
        FrameError::ReservedExtension.code(),
        ErrorCode::TruncatedFrame
    );

    // Carrier class and security tier tables
    assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("tor"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("mqtt"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("email"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));
    assert_eq!(carrier::class_of("unknown-carrier"), None);

    assert_eq!(carrier::security_tier_of("quic"), Some(3));
    assert_eq!(carrier::security_tier_of("tor"), Some(3));
    assert_eq!(carrier::security_tier_of("wss"), Some(2));
    assert_eq!(carrier::security_tier_of("mqtt"), Some(2));
    assert_eq!(carrier::security_tier_of("rest"), Some(2));
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
    assert_eq!(carrier::security_tier_of("email"), Some(1));
    assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
    assert_eq!(carrier::security_tier_of("unknown-carrier"), None);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn frame_v1_roundtrips_and_rejects_truncation_trailing_and_bad_major(
        frame in arb_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        bad_major in (0u16..=u16::MAX).prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
    ) {
        let encoded = frame.encode().unwrap();
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);

        // Endpoint kind matches FrameKind::from_wire exactly.
        match FrameKind::from_wire(frame.kind) {
            Some(expected) => prop_assert_eq!(frame.endpoint_kind(), Ok(expected)),
            None => prop_assert_eq!(frame.endpoint_kind(), Err(FrameError::UnknownKind(frame.kind))),
        }

        // Trailing bytes must be refused with FrameError::Trailing(trailing.len()).
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            FrameV1::decode(&with_trailing),
            Err(FrameError::Trailing(trailing.len()))
        );

        // Truncating at least one byte must be refused.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(FrameV1::decode(truncated).is_err());

        // Non-v1 major must encode, then be refused on decode with UnsupportedMajor.
        let wrong_major_frame = FrameV1 {
            major: bad_major,
            ..frame.clone()
        };
        let wrong_major_bytes = wrong_major_frame.encode().unwrap();
        prop_assert_eq!(
            FrameV1::decode(&wrong_major_bytes),
            Err(FrameError::UnsupportedMajor(bad_major))
        );

        // Reserved extension type 0x0000 must be refused at encode time.
        let mut reserved_ext = frame;
        reserved_ext.extensions.push((0, vec![1, 2, 3]));
        prop_assert_eq!(reserved_ext.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn extension_lookup_distinguishes_absent_unique_and_duplicate_keys(
        mut frame in arb_frame(),
        target_key in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..=16),
        val_b in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.retain(|(k, _)| *k != target_key);
        prop_assert_eq!(frame.extension(target_key), Ok(None));

        frame.extensions.push((target_key, val_a.clone()));
        prop_assert_eq!(frame.extension(target_key), Ok(Some(val_a.as_slice())));

        frame.extensions.push((target_key, val_b));
        prop_assert!(matches!(
            frame.extension(target_key),
            Err(FrameError::Malformed(_))
        ));
    }

    #[test]
    fn all_four_carrier_classes_preserve_exact_frame_bytes(
        frame in arb_frame(),
        extra_byte in any::<u8>(),
    ) {
        let raw = frame.encode().unwrap();

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &raw).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &raw);
        }

        // Stream framing rejects trailing bytes and truncated prefixes.
        let mut stream_unit = carrier::wrap(CarrierClass::Stream, &raw).unwrap();
        stream_unit.push(extra_byte);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_unit),
            Err(FrameError::Trailing(1))
        );
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &[0u8; 3]),
            Err(FrameError::Truncated)
        );
    }
}
