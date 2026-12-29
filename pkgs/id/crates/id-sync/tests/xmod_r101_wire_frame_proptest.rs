//! Property-based tests for `id_sync::wire_frame` (#4406, #5808, #21548).
//!
//! Covers canonical `FrameV1` encode/decode round-trips, trailing-byte and
//! unsupported-major rejection, reserved extension `0x0000` and duplicate
//! extension handling, `FrameKind` wire bijection, `FrameError::code` mapping,
//! and byte-preserving `carrier::{wrap, unwrap}` invariants across all four
//! carrier classes.

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=24)),
        0..=6,
    )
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

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn frame_v1_encode_decode_round_trips_and_rejects_trailing_or_bad_major(
        frame in arb_valid_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        bad_major in any::<u16>().prop_filter("non-v1 major", |&m| m != SCHEMA_MAJOR),
    ) {
        let Ok(encoded) = frame.encode() else {
            prop_assert!(false, "valid FrameV1 must encode");
            return Ok(());
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            prop_assert!(false, "encoded FrameV1 must decode canonically");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &frame);

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing);
        prop_assert_eq!(&trailing_err, &Err(FrameError::Trailing(trailing.len())));
        if let Err(err) = trailing_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        let mut wrong_major = frame;
        wrong_major.major = bad_major;
        let Ok(wrong_bytes) = wrong_major.encode() else {
            prop_assert!(false, "non-v1 major frame still encodes on the wire");
            return Ok(());
        };
        let major_err = FrameV1::decode(&wrong_bytes);
        prop_assert_eq!(&major_err, &Err(FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = major_err {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_enforces_unique_lookup(
        mut frame in arb_valid_frame(),
        reserved_payload in prop::collection::vec(any::<u8>(), 0..=16),
        dup_key in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..=12),
        val_b in prop::collection::vec(any::<u8>(), 0..=12),
    ) {
        frame.extensions.retain(|(k, _)| *k != dup_key);
        frame.extensions.push((dup_key, val_a.clone()));
        prop_assert_eq!(frame.extension(dup_key), Ok(Some(val_a.as_slice())));

        frame.extensions.push((dup_key, val_b));
        let dup_res = frame.extension(dup_key);
        prop_assert!(matches!(dup_res, Err(FrameError::Malformed(_))));

        frame.extensions.push((0, reserved_payload));
        let reserved_err = frame.encode();
        prop_assert_eq!(&reserved_err, &Err(FrameError::ReservedExtension));
        if let Err(err) = reserved_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_kind_wire_bijection_and_unknown_endpoint_kind(
        raw_kind in any::<u16>(),
        mut frame in arb_valid_frame(),
    ) {
        frame.kind = raw_kind;
        match FrameKind::from_wire(raw_kind) {
            Some(kind) => {
                prop_assert!(raw_kind <= 6);
                prop_assert_eq!(kind.wire(), raw_kind);
                prop_assert_eq!(frame.endpoint_kind(), Ok(kind));
            }
            None => {
                prop_assert!(raw_kind > 6);
                let err = frame.endpoint_kind();
                prop_assert_eq!(&err, &Err(FrameError::UnknownKind(raw_kind)));
                if let Err(e) = err {
                    prop_assert_eq!(e.code(), ErrorCode::UnknownType);
                }
            }
        }
    }

    #[test]
    fn carriers_preserve_exact_frame_bytes_and_reject_corrupted_stream_lengths(
        frame in arb_valid_frame(),
        extra_bytes in prop::collection::vec(any::<u8>(), 1..=8),
        oversize_delta in 1u32..=4096u32,
    ) {
        let Ok(encoded) = frame.encode() else {
            prop_assert!(false, "valid FrameV1 must encode");
            return Ok(());
        };

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let Ok(wrapped) = carrier::wrap(class, &encoded) else {
                prop_assert!(false, "carrier::wrap must succeed for valid FrameV1");
                return Ok(());
            };
            let Ok(unwrapped) = carrier::unwrap(class, &wrapped) else {
                prop_assert!(false, "carrier::unwrap must recover wrapped FrameV1");
                return Ok(());
            };
            prop_assert_eq!(unwrapped, encoded.clone());
        }

        // Stream carrier rejects trailing bytes and oversized declared length.
        let Ok(mut stream_unit) = carrier::wrap(CarrierClass::Stream, &encoded) else {
            prop_assert!(false, "stream wrap must succeed");
            return Ok(());
        };
        stream_unit.extend_from_slice(&extra_bytes);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_unit),
            Err(FrameError::Trailing(extra_bytes.len()))
        );

        let Ok(max_u32) = u32::try_from(MAX_FRAME_BYTES) else {
            prop_assert!(false, "MAX_FRAME_BYTES fits u32");
            return Ok(());
        };
        let declared_oversize = max_u32.saturating_add(oversize_delta);
        let mut bad_header = declared_oversize.to_be_bytes().to_vec();
        bad_header.extend_from_slice(&encoded);
        let oversize_err = carrier::unwrap(CarrierClass::Stream, &bad_header);
        prop_assert!(matches!(oversize_err, Err(FrameError::Oversized(_))));
        if let Err(err) = oversize_err {
            prop_assert_eq!(err.code(), ErrorCode::OversizedFrame);
        }
    }

    #[test]
    fn carrier_registry_lookup_is_consistent_and_fails_closed_on_unknown_names(
        unknown in "[a-z]{10,20}",
    ) {
        for (name, expected_class, expected_tier) in [
            ("quic", CarrierClass::Stream, 3u8),
            ("tor", CarrierClass::Stream, 3u8),
            ("wss", CarrierClass::Message, 2u8),
            ("mqtt", CarrierClass::Message, 2u8),
            ("rest", CarrierClass::Text, 2u8),
            ("email", CarrierClass::Text, 1u8),
            ("idbundle", CarrierClass::IdBundle, 1u8),
        ] {
            prop_assert_eq!(carrier::class_of(name), Some(expected_class));
            prop_assert_eq!(carrier::security_tier_of(name), Some(expected_tier));
        }
        prop_assert_eq!(carrier::security_tier_of("https-sse"), Some(2u8));
        prop_assert_eq!(carrier::class_of(&unknown), None);
        prop_assert_eq!(carrier::security_tier_of(&unknown), None);
    }
}
