//! Property-based audit tests for `id_sync::wire_frame` covering canonical
//! postcard round-trips, strict refusal error codes (trailing bytes,
//! truncation, unsupported major, reserved extension type 0x0000), D2
//! endpoint kind partitioning, duplicate extension rejection, and carrier
//! wrap/unwrap round-trips across Stream, Message, Text, and IdBundle
//! (Refs #4406, Refs #25105).

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn valid_frame_strategy() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        prop::array::uniform32(any::<u8>()),
        prop::option::of(prop::array::uniform32(any::<u8>())),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32)),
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
    fn frame_v1_canonical_encode_decode_round_trip(frame in valid_frame_strategy()) {
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        let decoded = match FrameV1::decode(&encoded) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };
        prop_assert_eq!(&decoded, &frame);

        let re_encoded = match decoded.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("re-encode failed: {err}"))),
        };
        prop_assert_eq!(re_encoded, encoded);
    }

    #[test]
    fn frame_v1_refuses_trailing_bytes_truncation_bad_major_and_reserved_ext(
        frame in valid_frame_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        bad_major in any::<u16>().prop_filter("non-v1 major", |&m| m != SCHEMA_MAJOR),
        reserved_payload in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };

        // Trailing bytes are strictly refused.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing);
        prop_assert_eq!(&trailing_err, &Err(FrameError::Trailing(trailing.len())));
        if let Err(err) = trailing_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        // Removing the final byte always fails with a truncation/malformed code.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            let trunc_res = FrameV1::decode(truncated);
            prop_assert!(trunc_res.is_err());
            if let Err(err) = trunc_res {
                prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
            }
        }

        // Unsupported major fails decode with UnsupportedMajor / UnsupportedVersion.
        let mut wrong_major = frame.clone();
        wrong_major.major = bad_major;
        let wrong_bytes = match wrong_major.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode bad major failed: {err}"))),
        };
        let major_res = FrameV1::decode(&wrong_bytes);
        prop_assert_eq!(&major_res, &Err(FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = major_res {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }

        // Extension type 0x0000 is reserved and refused on encode.
        let mut reserved = frame;
        reserved.extensions.push((0, reserved_payload));
        let ext_res = reserved.encode();
        prop_assert_eq!(&ext_res, &Err(FrameError::ReservedExtension));
        if let Err(err) = ext_res {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_kind_wire_table_and_endpoint_kind_partition(
        mut frame in valid_frame_strategy(),
        raw_kind in any::<u16>(),
    ) {
        frame.kind = raw_kind;
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };
        // Relays decode unknown kinds without refusing.
        let decoded = match FrameV1::decode(&encoded) {
            Ok(f) => f,
            Err(err) => return Err(TestCaseError::fail(format!("decode failed: {err}"))),
        };

        match FrameKind::from_wire(raw_kind) {
            Some(expected) => {
                prop_assert_eq!(expected.wire(), raw_kind);
                prop_assert_eq!(decoded.endpoint_kind(), Ok(expected));
            }
            None => {
                let res = decoded.endpoint_kind();
                prop_assert_eq!(&res, &Err(FrameError::UnknownKind(raw_kind)));
                if let Err(err) = res {
                    prop_assert_eq!(err.code(), ErrorCode::UnknownType);
                }
            }
        }
    }

    #[test]
    fn extension_lookup_returns_unique_value_and_rejects_duplicates(
        mut frame in valid_frame_strategy(),
        ext_kind in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..24),
        val_b in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        frame.extensions.retain(|(k, _)| *k != ext_kind);
        prop_assert_eq!(frame.extension(ext_kind), Ok(None));

        frame.extensions.push((ext_kind, val_a.clone()));
        prop_assert_eq!(frame.extension(ext_kind), Ok(Some(val_a.as_slice())));

        frame.extensions.push((ext_kind, val_b));
        prop_assert!(matches!(frame.extension(ext_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_canonical_bytes_across_all_classes(
        frame in valid_frame_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = match frame.encode() {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("encode failed: {err}"))),
        };

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = match carrier::wrap(class, &encoded) {
                Ok(bytes) => bytes,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "carrier::wrap({class:?}) failed: {err}"
                    )));
                }
            };
            let unwrapped = match carrier::unwrap(class, &wrapped) {
                Ok(bytes) => bytes,
                Err(err) => {
                    return Err(TestCaseError::fail(format!(
                        "carrier::unwrap({class:?}) failed: {err}"
                    )));
                }
            };
            prop_assert_eq!(unwrapped, encoded.clone());
        }

        // Stream carrier rejects trailing bytes and truncated prefixes.
        let stream_wrapped = match carrier::wrap(CarrierClass::Stream, &encoded) {
            Ok(bytes) => bytes,
            Err(err) => return Err(TestCaseError::fail(format!("stream wrap failed: {err}"))),
        };
        let mut with_extra = stream_wrapped.clone();
        with_extra.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &with_extra),
            Err(FrameError::Trailing(extra.len()))
        );
        prop_assert_eq!(
            carrier::unwrap(CarrierClass::Stream, &stream_wrapped[..3]),
            Err(FrameError::Truncated)
        );
    }
}
