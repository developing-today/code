//! Property-based tests for `id_sync::wire_frame`.
//!
//! Covers canonical `FrameV1` encode/decode round-trips, reserved extension
//! rejection, major-version validation, truncation and trailing-byte refusal,
//! `FrameKind` wire bijection and relay unknown-kind pass-through, duplicate
//! extension rejection, carrier class wrap/unwrap round-trips (`Stream`,
//! `Message`, `Text`, `IdBundle`), carrier registry fail-closed lookup, and
//! oversized input caps.

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn arb_extension() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=24))
}

fn arb_frame(major: u16) -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(arb_extension(), 0..=4),
        prop::collection::vec(any::<u8>(), 0..=128),
    )
        .prop_map(
            move |(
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
                major,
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

fn arb_carrier_class() -> impl Strategy<Value = carrier::CarrierClass> {
    prop_oneof![
        Just(carrier::CarrierClass::Stream),
        Just(carrier::CarrierClass::Message),
        Just(carrier::CarrierClass::Text),
        Just(carrier::CarrierClass::IdBundle),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn frame_v1_encode_decode_canonical_roundtrip(frame in arb_frame(SCHEMA_MAJOR)) {
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = FrameV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded
            .encode()
            .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err}")))?;
        prop_assert_eq!(reencoded, encoded);
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_zero(
        mut frame in arb_frame(SCHEMA_MAJOR),
        insert_pos in 0_usize..=8,
        val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        let idx = insert_pos.min(frame.extensions.len());
        frame.extensions.insert(idx, (0_u16, val));

        let Err(err) = frame.encode() else {
            return Err(TestCaseError::fail("extension type 0 must be rejected"));
        };
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(err, FrameError::ReservedExtension);
    }

    #[test]
    fn frame_v1_rejects_unsupported_major(
        major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        frame_template in arb_frame(SCHEMA_MAJOR),
    ) {
        let frame = FrameV1 {
            major,
            ..frame_template
        };
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let Err(err) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("unsupported major must fail decode"));
        };
        prop_assert_eq!(&err, &FrameError::UnsupportedMajor(major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
    }

    #[test]
    fn frame_v1_rejects_trailing_and_truncated_bytes(
        frame in arb_frame(SCHEMA_MAJOR),
        trailing in prop::collection::vec(any::<u8>(), 1..=24),
        cut_ratio in 0_u8..=99,
    ) {
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let Err(trailing_err) = FrameV1::decode(&with_trailing) else {
            return Err(TestCaseError::fail("trailing bytes must be rejected"));
        };
        prop_assert_eq!(&trailing_err, &FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);

        let cut = (encoded.len() * usize::from(cut_ratio)) / 100;
        let truncated = &encoded[..cut];
        let Err(trunc_err) = FrameV1::decode(truncated) else {
            return Err(TestCaseError::fail("truncated frame must be rejected"));
        };
        prop_assert_eq!(trunc_err.code(), ErrorCode::TruncatedFrame);
        prop_assert!(matches!(
            trunc_err,
            FrameError::Truncated | FrameError::Malformed(_)
        ));
    }

    #[test]
    fn frame_kind_wire_bijection_and_endpoint_kind(
        raw_kind in any::<u16>(),
        mut frame in arb_frame(SCHEMA_MAJOR),
    ) {
        frame.kind = raw_kind;
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        // Relay decode must succeed for any u16 kind.
        let decoded = FrameV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("relay decode failed: {err}")))?;
        prop_assert_eq!(decoded.kind, raw_kind);

        match FrameKind::from_wire(raw_kind) {
            Some(kind) => {
                prop_assert!(raw_kind <= 6);
                prop_assert_eq!(kind.wire(), raw_kind);
                prop_assert_eq!(decoded.endpoint_kind(), Ok(kind));
            }
            None => {
                prop_assert!(raw_kind > 6);
                let Err(err) = decoded.endpoint_kind() else {
                    return Err(TestCaseError::fail("unassigned kind must fail endpoint_kind"));
                };
                prop_assert_eq!(&err, &FrameError::UnknownKind(raw_kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn frame_v1_extension_lookup_unique_absent_and_duplicate(
        mut frame in arb_frame(SCHEMA_MAJOR),
        key in 1_u16..=u16::MAX,
        val1 in prop::collection::vec(any::<u8>(), 0..=16),
        val2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.retain(|(k, _)| *k != key);
        prop_assert_eq!(frame.extension(key), Ok(None));

        frame.extensions.push((key, val1.clone()));
        prop_assert_eq!(frame.extension(key), Ok(Some(val1.as_slice())));

        frame.extensions.push((key, val2));
        let Err(dup_err) = frame.extension(key) else {
            return Err(TestCaseError::fail("duplicate extension key must fail"));
        };
        prop_assert_eq!(dup_err.code(), ErrorCode::TruncatedFrame);
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
    }

    #[test]
    fn carrier_wrap_unwrap_roundtrip_preserves_exact_frame_bytes(
        frame in arb_frame(SCHEMA_MAJOR),
        class in arb_carrier_class(),
    ) {
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let wrapped = carrier::wrap(class, &encoded)
            .map_err(|err| TestCaseError::fail(format!("wrap failed: {err}")))?;

        match class {
            carrier::CarrierClass::Stream => {
                prop_assert_eq!(wrapped.len(), encoded.len() + 4);
                let mut trailing = wrapped.clone();
                trailing.push(0xAA);
                prop_assert_eq!(
                    carrier::unwrap(class, &trailing),
                    Err(FrameError::Trailing(1))
                );
                let short = &wrapped[..wrapped.len() - 1];
                prop_assert_eq!(carrier::unwrap(class, short), Err(FrameError::Truncated));
            }
            carrier::CarrierClass::Message => {
                prop_assert_eq!(&wrapped, &encoded);
            }
            carrier::CarrierClass::Text => {
                prop_assert!(!wrapped.contains(&b'='));
                prop_assert!(!wrapped.contains(&b'+'));
                prop_assert!(!wrapped.contains(&b'/'));
            }
            carrier::CarrierClass::IdBundle => {
                prop_assert!(!wrapped.is_empty());
            }
        }

        let recovered = carrier::unwrap(class, &wrapped)
            .map_err(|err| TestCaseError::fail(format!("unwrap failed: {err}")))?;
        prop_assert_eq!(recovered, encoded);
    }

    #[test]
    fn carrier_registry_is_consistent_and_fails_closed(unknown in "[a-z]{12,20}") {
        prop_assert_eq!(carrier::class_of("quic"), Some(carrier::CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("tor"), Some(carrier::CarrierClass::Stream));
        prop_assert_eq!(carrier::class_of("wss"), Some(carrier::CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("mqtt"), Some(carrier::CarrierClass::Message));
        prop_assert_eq!(carrier::class_of("rest"), Some(carrier::CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("email"), Some(carrier::CarrierClass::Text));
        prop_assert_eq!(carrier::class_of("idbundle"), Some(carrier::CarrierClass::IdBundle));
        prop_assert_eq!(carrier::class_of(&unknown), None);

        prop_assert_eq!(carrier::security_tier_of("quic"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("tor"), Some(3));
        prop_assert_eq!(carrier::security_tier_of("wss"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("mqtt"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("rest"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
        prop_assert_eq!(carrier::security_tier_of("email"), Some(1));
        prop_assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
        prop_assert_eq!(carrier::security_tier_of(&unknown), None);

        prop_assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
        prop_assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);
        prop_assert_eq!(carrier::IDBUNDLE_FRAME_ENTRY, "id-env/1/frame.bin");
        prop_assert_eq!(
            carrier::IDBUNDLE_FRAME_MEDIA_TYPE,
            "application/vnd.id-env.v1-frame"
        );
    }

    #[test]
    fn oversized_inputs_fail_before_parsing(extra in 1_usize..=16) {
        let oversized = vec![0_u8; MAX_FRAME_BYTES + extra];
        let Err(decode_err) = FrameV1::decode(&oversized) else {
            return Err(TestCaseError::fail("oversized decode must fail"));
        };
        prop_assert_eq!(&decode_err, &FrameError::Oversized(oversized.len()));
        prop_assert_eq!(decode_err.code(), ErrorCode::OversizedFrame);

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
        ] {
            let Err(wrap_err) = carrier::wrap(class, &oversized) else {
                return Err(TestCaseError::fail("oversized wrap must fail"));
            };
            prop_assert_eq!(wrap_err, FrameError::Oversized(oversized.len()));
        }

        let Err(msg_unwrap_err) = carrier::unwrap(carrier::CarrierClass::Message, &oversized) else {
            return Err(TestCaseError::fail("oversized message unwrap must fail"));
        };
        prop_assert_eq!(msg_unwrap_err, FrameError::Oversized(oversized.len()));
    }
}
