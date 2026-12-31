//! Property-based tests for `id_sync::wire_frame` (Run 109).
//!
//! Covers `FrameV1::encode`/`decode` canonical round-trips and `endpoint_kind`
//! discriminator mapping, rejection of trailing bytes, truncation, and
//! unsupported schema majors, and enforcement of reserved extension type
//! `0x0000` and `MAX_FRAME_BYTES`.
//!
//! Refs #4406, #5808, #21548

use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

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
        prop::collection::vec(
            (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..=16)),
            0..=4,
        ),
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
    /// Every valid `FrameV1` round-trips losslessly through canonical
    /// `encode` -> `decode`, and `endpoint_kind()` matches `FrameKind::from_wire`.
    #[test]
    fn prop_frame_v1_canonical_roundtrip_and_kind_table(frame in arb_frame()) {
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 failed to encode"));
        };
        prop_assert!(encoded.len() <= MAX_FRAME_BYTES);

        let Ok(decoded) = FrameV1::decode(&encoded) else {
            return Err(TestCaseError::fail("canonical FrameV1 failed to decode"));
        };
        prop_assert_eq!(&decoded, &frame);

        match FrameKind::from_wire(frame.kind) {
            Some(expected_kind) => {
                prop_assert_eq!(expected_kind.wire(), frame.kind);
                prop_assert_eq!(decoded.endpoint_kind(), Ok(expected_kind));
            }
            None => {
                let err = decoded.endpoint_kind();
                prop_assert_eq!(err.as_ref().err(), Some(&FrameError::UnknownKind(frame.kind)));
                if let Err(e) = err {
                    prop_assert_eq!(e.code(), ErrorCode::UnknownType);
                }
            }
        }
    }

    /// Trailing bytes, truncated prefixes, and non-`SCHEMA_MAJOR` majors are
    /// deterministically rejected with their corresponding `ErrorCode`.
    #[test]
    fn prop_frame_v1_rejects_trailing_truncation_and_wrong_major(
        mut frame in arb_frame(),
        trailing in prop::collection::vec(any::<u8>(), 1..=16),
        cut_ratio in 1_usize..=100,
        bad_major in any::<u16>().prop_filter("must not equal SCHEMA_MAJOR", |m| *m != SCHEMA_MAJOR),
    ) {
        let Ok(encoded) = frame.encode() else {
            return Err(TestCaseError::fail("valid FrameV1 failed to encode"));
        };

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_res = FrameV1::decode(&with_trailing);
        prop_assert_eq!(trailing_res.as_ref().err(), Some(&FrameError::Trailing(trailing.len())));
        if let Err(e) = trailing_res {
            prop_assert_eq!(e.code(), ErrorCode::TruncatedFrame);
        }

        let cut_len = (encoded.len().saturating_sub(1) * cut_ratio) / 100;
        prop_assert!(FrameV1::decode(&encoded[..cut_len]).is_err());

        frame.major = bad_major;
        let Ok(bad_major_bytes) = frame.encode() else {
            return Err(TestCaseError::fail("bad-major FrameV1 failed to encode"));
        };
        let major_res = FrameV1::decode(&bad_major_bytes);
        prop_assert_eq!(major_res.as_ref().err(), Some(&FrameError::UnsupportedMajor(bad_major)));
        if let Err(e) = major_res {
            prop_assert_eq!(e.code(), ErrorCode::UnsupportedVersion);
        }
    }

    /// Reserved extension type `0x0000` is refused by `encode`, and any byte
    /// slice exceeding `MAX_FRAME_BYTES` is refused by `decode` before parsing.
    #[test]
    fn prop_frame_v1_rejects_reserved_extension_and_oversized(
        mut frame in arb_frame(),
        ext_payload in prop::collection::vec(any::<u8>(), 0..=16),
        extra in 1_usize..=64,
    ) {
        frame.extensions.push((0_u16, ext_payload));
        let res = frame.encode();
        prop_assert_eq!(res.as_ref().err(), Some(&FrameError::ReservedExtension));
        if let Err(e) = res {
            prop_assert_eq!(e.code(), ErrorCode::TruncatedFrame);
        }

        let oversized = vec![0_u8; MAX_FRAME_BYTES + extra];
        let dec = FrameV1::decode(&oversized);
        prop_assert_eq!(dec.as_ref().err(), Some(&FrameError::Oversized(MAX_FRAME_BYTES + extra)));
        if let Err(e) = dec {
            prop_assert_eq!(e.code(), ErrorCode::OversizedFrame);
        }
    }
}
