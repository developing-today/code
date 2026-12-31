//! Property-based tests for `id_sync::wire_frame` canonical postcard framing,
//! D2 kind discriminators, and deterministic error-code mapping.

use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn arb_extensions() -> impl Strategy<Value = Vec<(u16, Vec<u8>)>> {
    prop::collection::vec(
        (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..32)),
        0..6,
    )
}

fn arb_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        proptest::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        arb_extensions(),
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
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn frame_kind_wire_discriminator_bijection_and_unknown_rejection(raw in any::<u16>()) {
        if raw <= 6 {
            let parsed = FrameKind::from_wire(raw);
            prop_assert!(parsed.is_some());
            if let Some(kind) = parsed {
                prop_assert_eq!(kind.wire(), raw);
            }
        } else {
            prop_assert_eq!(FrameKind::from_wire(raw), None);
        }
    }

    #[test]
    fn frame_v1_canonical_encode_decode_round_trips_and_enforces_endpoint_kind(
        frame in arb_frame(),
    ) {
        let encoded = frame.encode();
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            prop_assert!(bytes.len() <= MAX_FRAME_BYTES);
            let decoded = FrameV1::decode(&bytes);
            prop_assert_eq!(decoded.as_ref(), Ok(&frame));

            if let Ok(decoded_frame) = decoded {
                let reencoded = decoded_frame.encode();
                prop_assert_eq!(reencoded, Ok(bytes));

                if decoded_frame.kind <= 6 {
                    prop_assert!(decoded_frame.endpoint_kind().is_ok());
                } else {
                    let err = decoded_frame.endpoint_kind();
                    if let Err(e) = &err {
                        prop_assert_eq!(e.code(), ErrorCode::UnknownType);
                    }
                    prop_assert_eq!(err, Err(FrameError::UnknownKind(decoded_frame.kind)));
                }
            }
        }
    }

    #[test]
    fn frame_v1_rejects_trailing_bytes_truncation_and_reserved_extension(
        mut frame in arb_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let encoded = frame.encode();
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            // Appending trailing bytes must fail with FrameError::Trailing.
            let mut with_trailing = bytes.clone();
            with_trailing.extend_from_slice(&trailing);
            let trailing_res = FrameV1::decode(&with_trailing);
            if let Err(err) = &trailing_res {
                prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
            }
            prop_assert_eq!(trailing_res, Err(FrameError::Trailing(trailing.len())));

            // Dropping the final byte must fail decode.
            if !bytes.is_empty() {
                let truncated = &bytes[..bytes.len() - 1];
                prop_assert!(FrameV1::decode(truncated).is_err());
            }
        }

        // Reserved extension type 0x0000 must fail at encode time.
        frame.extensions.push((0, vec![1, 2, 3]));
        let reserved_res = frame.encode();
        if let Err(err) = &reserved_res {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
        prop_assert_eq!(reserved_res, Err(FrameError::ReservedExtension));
    }

    #[test]
    fn frame_v1_rejects_unsupported_major_and_oversized_inputs(
        mut frame in arb_frame(),
        bad_major in any::<u16>(),
    ) {
        prop_assume!(bad_major != SCHEMA_MAJOR);
        frame.major = bad_major;

        let encoded = frame.encode();
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded = FrameV1::decode(&bytes);
            if let Err(err) = &decoded {
                prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
            }
            prop_assert_eq!(decoded, Err(FrameError::UnsupportedMajor(bad_major)));
        }
    }
}

#[test]
fn frame_v1_rejects_oversized_slice_before_parsing() {
    let oversized = vec![0_u8; MAX_FRAME_BYTES + 1];
    let err = FrameV1::decode(&oversized);
    assert_eq!(err, Err(FrameError::Oversized(MAX_FRAME_BYTES + 1)));
    if let Err(e) = err {
        assert_eq!(e.code(), ErrorCode::OversizedFrame);
    }
}
