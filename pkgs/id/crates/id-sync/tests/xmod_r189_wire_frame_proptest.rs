//! Property-based tests for `id_sync::wire_frame` FrameV1 encoding and carriers (Refs #5808, #21548).

use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR,
    carrier::{self, CarrierClass},
};
use proptest::prelude::*;

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        0u16..10,
        0u16..12,
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..24)),
            0..4,
        ),
        prop::collection::vec(any::<u8>(), 0..128),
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
    fn frame_v1_encode_decode_round_trip_and_canonical_idempotence(frame in arb_frame()) {
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = FrameV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &frame);

        let reencoded = decoded
            .encode()
            .map_err(|err| TestCaseError::fail(format!("re-encode failed: {err}")))?;
        prop_assert_eq!(reencoded, encoded);

        match FrameKind::from_wire(frame.kind) {
            Some(expected) => {
                prop_assert_eq!(expected.wire(), frame.kind);
                prop_assert_eq!(decoded.endpoint_kind(), Ok(expected));
            }
            None => {
                let err = decoded.endpoint_kind();
                prop_assert_eq!(err, Err(FrameError::UnknownKind(frame.kind)));
                prop_assert_eq!(FrameError::UnknownKind(frame.kind).code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_wrong_major_truncation_and_trailing_bytes(
        mut frame in arb_frame(),
        bad_major in (0u16..=u16::MAX).prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        // Trailing bytes are always refused with exact trailing count.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(FrameV1::decode(&with_trailing), Err(FrameError::Trailing(trailing.len())));

        // Truncated bytes are refused.
        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            let res = FrameV1::decode(truncated);
            prop_assert!(matches!(res, Err(FrameError::Truncated | FrameError::Malformed(_))));
        }

        // Wrong schema major is refused with UnsupportedMajor / UnsupportedVersion.
        let mut wrong_major = frame.clone();
        wrong_major.major = bad_major;
        let wrong_bytes = wrong_major
            .encode()
            .map_err(|err| TestCaseError::fail(format!("wrong major encode failed: {err}")))?;
        let major_err = FrameV1::decode(&wrong_bytes);
        prop_assert_eq!(major_err, Err(FrameError::UnsupportedMajor(bad_major)));
        prop_assert_eq!(
            FrameError::UnsupportedMajor(bad_major).code(),
            ErrorCode::UnsupportedVersion
        );

        // Extension type 0x0000 is reserved and rejected on encode.
        frame.extensions.push((0u16, vec![1, 2, 3]));
        prop_assert_eq!(frame.encode(), Err(FrameError::ReservedExtension));
    }

    #[test]
    fn frame_v1_extension_lookup_returns_unique_entry_and_rejects_duplicates(
        mut frame in arb_frame(),
        ext_key in 1u16..=u16::MAX,
        val_a in prop::collection::vec(any::<u8>(), 0..16),
        val_b in prop::collection::vec(any::<u8>(), 0..16),
    ) {
        frame.extensions.clear();
        prop_assert_eq!(frame.extension(ext_key), Ok(None));

        frame.extensions.push((ext_key, val_a.clone()));
        prop_assert_eq!(frame.extension(ext_key), Ok(Some(val_a.as_slice())));

        frame.extensions.push((ext_key, val_b));
        prop_assert!(matches!(frame.extension(ext_key), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_exact_frame_bytes_across_all_classes(frame in arb_frame()) {
        let raw = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;

        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &raw)
                .map_err(|err| TestCaseError::fail(format!("wrap {class:?} failed: {err}")))?;
            let unwrapped = carrier::unwrap(class, &wrapped)
                .map_err(|err| TestCaseError::fail(format!("unwrap {class:?} failed: {err}")))?;
            prop_assert_eq!(unwrapped, raw.clone());
        }

        // Stream framing rejects trailing bytes and short prefixes.
        let mut stream = carrier::wrap(CarrierClass::Stream, &raw)
            .map_err(|err| TestCaseError::fail(format!("stream wrap failed: {err}")))?;
        stream.push(0xAA);
        prop_assert_eq!(carrier::unwrap(CarrierClass::Stream, &stream), Err(FrameError::Trailing(1)));
        prop_assert_eq!(carrier::unwrap(CarrierClass::Stream, &[0u8; 3]), Err(FrameError::Truncated));
    }
}
