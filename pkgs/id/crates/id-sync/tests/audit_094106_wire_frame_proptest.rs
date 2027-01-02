//! Property-based and contract tests for `id_sync::wire_frame`
//! (Refs #5808, #21548, #4406).
//!
//! Covers:
//! - Canonical `FrameV1::encode` / `FrameV1::decode` round-trips across
//!   assigned and unassigned `kind` values (relay transparency), plus strict
//!   rejection of trailing bytes and truncated prefixes.
//! - Rejection of reserved extension type `0x0000`, duplicate extension lookup
//!   in `FrameV1::extension`, and `UnsupportedMajor` on `major != SCHEMA_MAJOR`.
//! - Bijection of `FrameKind::wire` / `FrameKind::from_wire` and
//!   `FrameV1::endpoint_kind` classification.
//! - Exact byte-for-byte carrier round-trips across `Stream`, `Message`,
//!   `Text`, and `IdBundle`, plus stream length-prefix/truncation/trailing and
//!   text-armor error paths.
//! - Constants, flag bit disjointness, `FrameError::code()` mapping, and
//!   carrier registry contracts.

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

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
        prop::collection::vec(
            (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32)),
            0..6,
        ),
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
    fn frame_v1_encode_decode_roundtrips_and_rejects_trailing_and_truncation(
        frame in valid_frame_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..32),
        cut_ratio in 0_usize..100,
    ) {
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "valid frame failed to encode: {err}");
                return Ok(());
            }
        };
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let decoded = match FrameV1::decode(&encoded) {
            Ok(value) => value,
            Err(err) => {
                prop_assert!(false, "canonical frame failed to decode: {err}");
                return Ok(());
            }
        };
        prop_assert_eq!(decoded, frame);

        // Appending any trailing bytes is strictly refused.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing);
        prop_assert_eq!(trailing_err, Err(FrameError::Trailing(trailing.len())));

        // Truncating to any strict prefix fails closed with Truncated.
        let cut = (encoded.len().saturating_sub(1)).min(
            encoded.len().saturating_mul(cut_ratio) / 100,
        );
        if let Some(prefix) = encoded.get(..cut) {
            let truncated = FrameV1::decode(prefix);
            prop_assert_eq!(truncated, Err(FrameError::Truncated));
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_duplicate_lookup_and_unsupported_major(
        mut frame in valid_frame_strategy(),
        bad_major in any::<u16>().prop_filter("major != SCHEMA_MAJOR", |m| *m != SCHEMA_MAJOR),
        ext_kind in 1_u16..=u16::MAX,
        ext_val_a in prop::collection::vec(any::<u8>(), 0..16),
        ext_val_b in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        // Unsupported major encodes cleanly, then decode refuses with UnsupportedMajor.
        frame.major = bad_major;
        let encoded_bad_major = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "non-v1 major frame failed to encode: {err}");
                return Ok(());
            }
        };
        let decoded_bad_major = FrameV1::decode(&encoded_bad_major);
        prop_assert_eq!(&decoded_bad_major, &Err(FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = decoded_bad_major {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }

        // Restore v1 major and verify extension lookup semantics.
        frame.major = SCHEMA_MAJOR;
        frame.extensions.clear();
        prop_assert_eq!(frame.extension(ext_kind), Ok(None));

        frame.extensions.push((ext_kind, ext_val_a.clone()));
        prop_assert_eq!(frame.extension(ext_kind), Ok(Some(ext_val_a.as_slice())));

        frame.extensions.push((ext_kind, ext_val_b));
        prop_assert!(matches!(frame.extension(ext_kind), Err(FrameError::Malformed(_))));

        // Reserved extension type 0x0000 is refused on encode.
        frame.extensions.push((0, Vec::new()));
        let reserved_err = frame.encode();
        prop_assert_eq!(&reserved_err, &Err(FrameError::ReservedExtension));
        if let Err(err) = reserved_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_kind_wire_bijection_and_endpoint_kind_classification(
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
                let err = frame.endpoint_kind();
                prop_assert_eq!(&err, &Err(FrameError::UnknownKind(raw_kind)));
                if let Err(e) = err {
                    prop_assert_eq!(e.code(), ErrorCode::UnknownType);
                }
            }
        }
    }

    #[test]
    fn carrier_roundtrips_and_stream_text_error_paths(
        frame in valid_frame_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..16),
        oversized_delta in 1_u32..4096,
    ) {
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => {
                prop_assert!(false, "valid frame failed to encode: {err}");
                return Ok(());
            }
        };

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let wrapped = match carrier::wrap(class, &encoded) {
                Ok(unit) => unit,
                Err(err) => {
                    prop_assert!(false, "carrier wrap failed for {class:?}: {err}");
                    return Ok(());
                }
            };
            let unwrapped = match carrier::unwrap(class, &wrapped) {
                Ok(bytes) => bytes,
                Err(err) => {
                    prop_assert!(false, "carrier unwrap failed for {class:?}: {err}");
                    return Ok(());
                }
            };
            prop_assert_eq!(unwrapped.as_slice(), encoded.as_slice());
        }

        // Stream carrier: trailing bytes and truncation fail closed.
        if let Ok(stream_unit) = carrier::wrap(carrier::CarrierClass::Stream, &encoded) {
            let mut with_extra = stream_unit.clone();
            with_extra.extend_from_slice(&extra);
            prop_assert_eq!(
                carrier::unwrap(carrier::CarrierClass::Stream, &with_extra),
                Err(FrameError::Trailing(extra.len()))
            );

            if let Some(short) = stream_unit.get(..stream_unit.len().saturating_sub(1)) {
                prop_assert_eq!(
                    carrier::unwrap(carrier::CarrierClass::Stream, short),
                    Err(FrameError::Truncated)
                );
            }
        }

        // Stream carrier: length prefix over MAX_FRAME_BYTES fails with Oversized.
        let claimed = u32::try_from(MAX_FRAME_BYTES)
            .unwrap_or(u32::MAX)
            .saturating_add(oversized_delta);
        let claimed_usize = usize::try_from(claimed).unwrap_or(usize::MAX);
        let header = claimed.to_be_bytes();
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &header),
            Err(FrameError::Oversized(claimed_usize))
        );

        // Text carrier: invalid base64url characters fail closed with Malformed.
        let mut invalid_text = b"not!valid+base64=".to_vec();
        invalid_text.extend_from_slice(&extra);
        prop_assert!(matches!(
            carrier::unwrap(carrier::CarrierClass::Text, &invalid_text),
            Err(FrameError::Malformed(_))
        ));
    }
}

#[test]
fn wire_frame_constants_error_codes_and_carrier_registry_contract() {
    assert_eq!(SCHEMA_MAJOR, 1);
    assert_eq!(MAX_FRAME_BYTES, 1 << 20);
    assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
    assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
    assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);

    // Carrier class and security-tier registry checks.
    assert_eq!(
        carrier::class_of("quic"),
        Some(carrier::CarrierClass::Stream)
    );
    assert_eq!(
        carrier::class_of("tor"),
        Some(carrier::CarrierClass::Stream)
    );
    assert_eq!(
        carrier::class_of("wss"),
        Some(carrier::CarrierClass::Message)
    );
    assert_eq!(
        carrier::class_of("mqtt"),
        Some(carrier::CarrierClass::Message)
    );
    assert_eq!(carrier::class_of("rest"), Some(carrier::CarrierClass::Text));
    assert_eq!(
        carrier::class_of("email"),
        Some(carrier::CarrierClass::Text)
    );
    assert_eq!(
        carrier::class_of("idbundle"),
        Some(carrier::CarrierClass::IdBundle)
    );
    assert_eq!(carrier::class_of("https-sse"), None);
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

    // ErrorCode mapping for every FrameError variant.
    assert_eq!(FrameError::Oversized(1).code(), ErrorCode::OversizedFrame);
    assert_eq!(
        FrameError::OversizedCarrier {
            length: 10,
            limit: 5,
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
        FrameError::Malformed(String::from("bad")).code(),
        ErrorCode::TruncatedFrame
    );
    assert_eq!(
        FrameError::ReservedExtension.code(),
        ErrorCode::TruncatedFrame
    );
}
