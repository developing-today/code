#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `id_sync::wire_frame`.
//!
//! Verifies `FrameKind` wire round-trips, canonical `FrameV1` encode/decode
//! determinism, refusal/error-code mappings (reserved extensions, unsupported
//! major, truncation, trailing bytes, duplicate extensions), and carrier
//! wrapping/unwrapping invariants across `Stream`, `Message`, `Text`, and
//! `IdBundle`.

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_unique_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::btree_map(
        1_u16..=u16::MAX,
        prop::collection::vec(any::<u8>(), 0..=32),
        0..=6,
    )
    .prop_map(|map| map.into_iter().collect())
}

fn arb_valid_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        prop::sample::select(vec![
            0_u8,
            FLAG_COMPRESSED,
            FLAG_ENCRYPTED,
            FLAG_FRAGMENTED,
            FLAG_COMPRESSED | FLAG_ENCRYPTED,
            FLAG_COMPRESSED | FLAG_ENCRYPTED | FLAG_FRAGMENTED,
        ]),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_unique_extensions(),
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
    fn frame_kind_wire_roundtrip_and_unassigned_rejection(raw in any::<u16>()) {
        if raw <= 6 {
            let kind = FrameKind::from_wire(raw).unwrap();
            prop_assert_eq!(kind.wire(), raw);
        } else {
            prop_assert_eq!(FrameKind::from_wire(raw), None);
        }
    }

    #[test]
    fn canonical_frame_v1_encode_decode_roundtrip(frame in arb_valid_frame()) {
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded.encode().unwrap();
        prop_assert_eq!(reencoded, encoded);

        match FrameKind::from_wire(frame.kind) {
            Some(expected) => prop_assert_eq!(decoded.endpoint_kind(), Ok(expected)),
            None => {
                let err = decoded.endpoint_kind().unwrap_err();
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
                prop_assert_eq!(err, FrameError::UnknownKind(frame.kind));
            }
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_unsupported_major(
        mut frame in arb_valid_frame(),
        bad_major in (0_u16..=u16::MAX).prop_filter("major != 1", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let mut reserved_frame = frame.clone();
        reserved_frame.extensions.push((0, ext_val));
        let reserved_err = reserved_frame.encode().unwrap_err();
        prop_assert_eq!(reserved_err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(reserved_err, FrameError::ReservedExtension);

        frame.major = bad_major;
        let bytes = frame.encode().unwrap();
        let major_err = FrameV1::decode(&bytes).unwrap_err();
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);
        prop_assert_eq!(major_err, FrameError::UnsupportedMajor(bad_major));
    }

    #[test]
    fn frame_v1_rejects_truncation_and_trailing_bytes(
        frame in arb_valid_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=24),
        cut_seed in any::<usize>(),
    ) {
        let encoded = frame.encode().unwrap();

        // Trailing bytes must always fail with FrameError::Trailing.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(trailing_err, FrameError::Trailing(trailing.len()));

        // Truncating by at least 1 byte must never succeed.
        let cut = cut_seed % encoded.len();
        let truncated = &encoded[..cut];
        let trunc_err = FrameV1::decode(truncated).unwrap_err();
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_extension_lookup_and_duplicate_rejection(
        mut frame in arb_valid_frame(),
        dup_kind in 1_u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=16),
        v2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.retain(|(k, _)| *k != dup_kind);
        prop_assert_eq!(frame.extension(dup_kind), Ok(None));

        frame.extensions.push((dup_kind, v1.clone()));
        prop_assert_eq!(frame.extension(dup_kind), Ok(Some(v1.as_slice())));

        frame.extensions.push((dup_kind, v2));
        prop_assert!(matches!(frame.extension(dup_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn all_carrier_classes_preserve_exact_frame_bytes(
        frame in arb_valid_frame(),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &encoded);
        }

        // Stream framing rejects trailing bytes and truncated prefixes/bodies.
        let mut stream_unit = carrier::wrap(CarrierClass::Stream, &encoded).unwrap();
        stream_unit.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_unit),
            Err(FrameError::Trailing(extra.len()))
        );

        let short_prefix = &stream_unit[..3];
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, short_prefix),
            Err(FrameError::Truncated)
        );
    }

    #[test]
    fn carrier_registry_fails_closed_for_unknown_names(name in "[a-z]{12,20}") {
        prop_assert_eq!(carrier::class_of(&name), None);
        prop_assert_eq!(carrier::security_tier_of(&name), None);
    }
}

#[test]
fn carrier_registry_known_names_and_tiers() {
    assert_eq!(carrier::class_of("quic"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("tor"), Some(CarrierClass::Stream));
    assert_eq!(carrier::class_of("wss"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("mqtt"), Some(CarrierClass::Message));
    assert_eq!(carrier::class_of("rest"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("email"), Some(CarrierClass::Text));
    assert_eq!(carrier::class_of("idbundle"), Some(CarrierClass::IdBundle));

    assert_eq!(carrier::security_tier_of("quic"), Some(3));
    assert_eq!(carrier::security_tier_of("tor"), Some(3));
    assert_eq!(carrier::security_tier_of("wss"), Some(2));
    assert_eq!(carrier::security_tier_of("mqtt"), Some(2));
    assert_eq!(carrier::security_tier_of("rest"), Some(2));
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
    assert_eq!(carrier::security_tier_of("email"), Some(1));
    assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
}
