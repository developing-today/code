#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based audit suite for `id_sync::wire_frame` (#5808, #21548).
//!
//! Covers:
//! 1. Canonical `FrameV1::encode` / `FrameV1::decode` round-trips and byte idempotence.
//! 2. `UnsupportedMajor` and `ReservedExtension` (`0x0000`) refusals with D2 `ErrorCode` mapping.
//! 3. Truncation and trailing-byte rejection on canonical encoded frames.
//! 4. `FrameKind::from_wire` / `wire` bijection and `endpoint_kind` partition.
//! 5. `FrameV1::extension` absent, unique, and duplicate-key refusal invariants.
//! 6. `carrier::{Stream, Message, Text}` wrap/unwrap round-trips and framing errors.
//! 7. `carrier::IdBundle` wrap/unwrap round-trips and tamper/invalid-frame rejection.
//! 8. Carrier registry `class_of` and `security_tier_of` fail-closed invariants.

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn ext_entry_strategy() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32))
}

fn valid_frame_strategy() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(ext_entry_strategy(), 0..6),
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn frame_v1_encode_decode_roundtrip_canonical(frame in valid_frame_strategy()) {
        // Flag constants are distinct single bits in the low nibble.
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
        prop_assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);

        let bytes = frame.encode().expect("valid frame encodes");
        prop_assert!(bytes.len() <= MAX_FRAME_BYTES);
        let decoded = FrameV1::decode(&bytes).expect("canonical bytes decode");
        prop_assert_eq!(&decoded, &frame);
        let reencoded = decoded.encode().expect("decoded frame re-encodes");
        prop_assert_eq!(reencoded, bytes);
    }

    #[test]
    fn frame_v1_rejects_unsupported_major_and_reserved_extension(
        mut frame in valid_frame_strategy(),
        bad_major in any::<u16>().prop_filter("non-v1 major", |&m| m != SCHEMA_MAJOR),
        reserved_val in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let mut wrong_major = frame.clone();
        wrong_major.major = bad_major;
        let encoded = wrong_major.encode().expect("wrong-major frame encodes for wire vector");
        let err = FrameV1::decode(&encoded).expect_err("wrong major must be refused on decode");
        prop_assert_eq!(err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        frame.extensions.push((0x0000, reserved_val));
        let res_err = frame.encode().expect_err("reserved extension 0x0000 must fail encode");
        prop_assert_eq!(res_err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(res_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_rejects_truncation_and_trailing_bytes(
        frame in valid_frame_strategy(),
        cut_seed in any::<usize>(),
        trailing in prop::collection::vec(any::<u8>(), 1..=32),
    ) {
        let bytes = frame.encode().expect("valid frame encodes");
        prop_assert!(!bytes.is_empty());
        let cut = cut_seed % bytes.len();
        let truncated_err = FrameV1::decode(&bytes[..cut]).expect_err("truncated frame must fail");
        prop_assert_eq!(truncated_err.code(), ErrorCode::TruncatedFrame);

        let mut extended = bytes.clone();
        extended.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&extended).expect_err("trailing bytes must fail");
        prop_assert_eq!(trailing_err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_kind_wire_roundtrip_and_endpoint_kind_partition(
        mut frame in valid_frame_strategy(),
        raw_kind in any::<u16>(),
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
                let err = frame.endpoint_kind().expect_err("unassigned kind must fail endpoint_kind");
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(raw_kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn extension_lookup_unique_absent_and_duplicate(
        mut frame in valid_frame_strategy(),
        target_key in 1_u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..24),
        val_b in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        frame.extensions.retain(|(k, _)| *k != target_key);
        prop_assert_eq!(frame.extension(target_key), Ok(None));

        frame.extensions.push((target_key, val_a.clone()));
        prop_assert_eq!(frame.extension(target_key), Ok(Some(val_a.as_slice())));

        frame.extensions.push((target_key, val_b));
        let dup_err = frame.extension(target_key).expect_err("duplicate extension must fail");
        prop_assert!(matches!(dup_err, FrameError::Malformed(_)));
        prop_assert_eq!(dup_err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn stream_message_text_carrier_roundtrip_and_framing_errors(
        frame in valid_frame_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let bytes = frame.encode().expect("valid frame encodes");

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
        ] {
            let wrapped = carrier::wrap(class, &bytes).expect("wrap succeeds");
            let unwrapped = carrier::unwrap(class, &wrapped).expect("unwrap succeeds");
            prop_assert_eq!(unwrapped, bytes.clone());
        }

        // Stream framing boundary checks: <4 bytes truncated, trailing bytes rejected, oversized prefix rejected.
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &bytes[..bytes.len().min(3)]),
            Err(FrameError::Truncated)
        );
        let mut stream_trailing = carrier::wrap(carrier::CarrierClass::Stream, &bytes).unwrap();
        stream_trailing.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &stream_trailing),
            Err(FrameError::Trailing(extra.len()))
        );
        let over_len = u32::try_from(MAX_FRAME_BYTES + 1).unwrap();
        let mut oversized_unit = over_len.to_be_bytes().to_vec();
        oversized_unit.extend_from_slice(&extra);
        let over_err = carrier::unwrap(carrier::CarrierClass::Stream, &oversized_unit)
            .expect_err("oversized stream prefix must fail");
        prop_assert_eq!(over_err.clone(), FrameError::Oversized(MAX_FRAME_BYTES + 1));
        prop_assert_eq!(over_err.code(), ErrorCode::OversizedFrame);

        // Text carrier rejects invalid base64url characters (e.g. '+' or '=').
        let text_err = carrier::unwrap(carrier::CarrierClass::Text, b"not+valid=base64url!")
            .expect_err("invalid base64url must fail");
        prop_assert!(matches!(text_err, FrameError::Malformed(_)));
    }

    #[test]
    fn idbundle_carrier_roundtrip_and_tamper_rejection(frame in valid_frame_strategy()) {
        let bytes = frame.encode().expect("valid frame encodes");
        let bundled = carrier::wrap(carrier::CarrierClass::IdBundle, &bytes)
            .expect("canonical frame wraps in IDBUNDLE/1");
        let recovered = carrier::unwrap(carrier::CarrierClass::IdBundle, &bundled)
            .expect("IDBUNDLE/1 unwraps");
        prop_assert_eq!(recovered, bytes);

        let mut tamper_head = bundled.clone();
        tamper_head[0] ^= 0xff;
        prop_assert!(carrier::unwrap(carrier::CarrierClass::IdBundle, &tamper_head).is_err());

        let mut tamper_tail = bundled;
        let last = tamper_tail.len() - 1;
        tamper_tail[last] ^= 0xff;
        prop_assert!(carrier::unwrap(carrier::CarrierClass::IdBundle, &tamper_tail).is_err());

        // Non-frame garbage must be refused by IdBundle wrap because it validates FrameV1::decode.
        prop_assert!(carrier::wrap(carrier::CarrierClass::IdBundle, &[]).is_err());
    }

    #[test]
    fn carrier_registry_class_and_security_tier_invariants(
        unknown in "[a-z0-9_-]{1,16}".prop_filter("unregistered carrier", |s| {
            !matches!(
                s.as_str(),
                "quic" | "tor" | "wss" | "mqtt" | "rest" | "https-sse" | "email" | "idbundle"
            )
        }),
    ) {
        for name in ["quic", "tor", "wss", "mqtt", "rest", "email", "idbundle"] {
            prop_assert!(carrier::class_of(name).is_some());
            let tier = carrier::security_tier_of(name).expect("registered carrier has tier");
            prop_assert!((1..=3).contains(&tier));
        }
        prop_assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
        prop_assert_eq!(carrier::class_of(&unknown), None);
        prop_assert_eq!(carrier::security_tier_of(&unknown), None);
    }
}
