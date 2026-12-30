//! Property-based tests for #5808 postcard wire schema v1 (`wire_frame.rs`).
//!
//! Verifies `FrameKind` wire bijection, `FrameV1::encode`/`decode` canonical
//! round-trip and error paths (trailing bytes, truncation, unsupported major,
//! reserved extension `0x0000`, duplicate extension lookup), and byte-exact
//! `carrier::{wrap, unwrap}` round-trips across Stream, Message, Text, and
//! IdBundle carriers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR, carrier};
use proptest::prelude::*;

fn ext_strategy() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=32)),
        0..=4,
    )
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
        ext_strategy(),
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
    fn frame_kind_wire_bijection_and_unknown_rejection(raw in any::<u16>()) {
        match FrameKind::from_wire(raw) {
            Some(kind) => {
                prop_assert!(raw <= 6);
                prop_assert_eq!(kind.wire(), raw);
            }
            None => {
                prop_assert!(raw > 6);
            }
        }
    }

    #[test]
    fn frame_v1_canonical_round_trip_and_endpoint_kind(
        frame in valid_frame_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let encoded = frame.encode().unwrap();
        let decoded = FrameV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &frame);
        // Canonical re-encoding is byte-for-byte identical.
        prop_assert_eq!(decoded.encode().unwrap(), encoded.clone());

        // Endpoint kind agrees with FrameKind::from_wire.
        match FrameKind::from_wire(frame.kind) {
            Some(expected) => prop_assert_eq!(decoded.endpoint_kind(), Ok(expected)),
            None => {
                let err = decoded.endpoint_kind().unwrap_err();
                prop_assert_eq!(err.clone(), FrameError::UnknownKind(frame.kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }

        // Appending trailing bytes is always refused with Trailing(len).
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::Trailing(trailing.len()));
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);

        // Truncating any non-empty prefix fails cleanly without panicking.
        let truncated = &encoded[..encoded.len() - 1];
        prop_assert!(FrameV1::decode(truncated).is_err());
    }

    #[test]
    fn frame_v1_rejects_unsupported_major_and_reserved_extension(
        mut frame in valid_frame_strategy(),
        bad_major in any::<u16>().prop_filter("major != 1", |m| *m != SCHEMA_MAJOR),
        ext_val in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Unsupported major round-trips through encode (raw writer) but is refused by decode.
        frame.major = bad_major;
        let bad_major_bytes = frame.encode().unwrap();
        let err = FrameV1::decode(&bad_major_bytes).unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::UnsupportedMajor(bad_major));
        prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);

        // Reserved extension type 0x0000 is refused at encode time.
        frame.major = SCHEMA_MAJOR;
        frame.extensions.push((0, ext_val));
        let err = frame.encode().unwrap_err();
        prop_assert_eq!(err.clone(), FrameError::ReservedExtension);
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
    }

    #[test]
    fn frame_v1_extension_lookup_detects_duplicates(
        mut frame in valid_frame_strategy(),
        target_kind in 1u16..=u16::MAX,
        v1 in prop::collection::vec(any::<u8>(), 0..=16),
        v2 in prop::collection::vec(any::<u8>(), 0..=16),
    ) {
        frame.extensions.retain(|(k, _)| *k != target_kind);
        prop_assert_eq!(frame.extension(target_kind).unwrap(), None);

        frame.extensions.push((target_kind, v1.clone()));
        prop_assert_eq!(frame.extension(target_kind).unwrap(), Some(v1.as_slice()));

        frame.extensions.push((target_kind, v2));
        prop_assert!(matches!(frame.extension(target_kind), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_frame_bytes_across_all_classes(
        frame in valid_frame_strategy(),
        extra in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = frame.encode().unwrap();
        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded).unwrap();
            let unwrapped = carrier::unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&unwrapped, &encoded);
        }

        // Stream carrier rejects truncated and trailing units cleanly.
        let stream_wrapped = carrier::wrap(carrier::CarrierClass::Stream, &encoded).unwrap();
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &stream_wrapped[..3]),
            Err(FrameError::Truncated)
        );
        prop_assert_eq!(
            carrier::unwrap(
                carrier::CarrierClass::Stream,
                &stream_wrapped[..stream_wrapped.len() - 1]
            ),
            Err(FrameError::Truncated)
        );
        let mut with_extra = stream_wrapped;
        with_extra.extend_from_slice(&extra);
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &with_extra),
            Err(FrameError::Trailing(extra.len()))
        );
    }
}
