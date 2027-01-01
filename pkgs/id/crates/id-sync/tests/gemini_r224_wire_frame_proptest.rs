//! Property-based integration tests for `id_sync::wire_frame`
//! postcard schema v1 canonical encode/decode round-trips, discriminator
//! tables, extension invariants, and typed error codes (Refs #5808).

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn sample_frame(
    major: u16,
    minor: u16,
    kind: u16,
    flags: u8,
    sender: [u8; 32],
    recipient: Option<[u8; 32]>,
    stream_id: u64,
    sequence: u64,
    timestamp_ms: u64,
    extensions: Vec<(u16, Vec<u8>)>,
    payload: Vec<u8>,
) -> FrameV1 {
    FrameV1 {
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
    }
}

proptest! {
    #[test]
    fn frame_kind_wire_roundtrip_and_flag_constants_are_stable(raw in any::<u16>()) {
        prop_assert_eq!(SCHEMA_MAJOR, 1);
        prop_assert_eq!(MAX_FRAME_BYTES, 1 << 20);
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_ENCRYPTED, 0);
        prop_assert_eq!(FLAG_COMPRESSED & FLAG_FRAGMENTED, 0);
        prop_assert_eq!(FLAG_ENCRYPTED & FLAG_FRAGMENTED, 0);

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
    fn frame_v1_canonical_encode_decode_roundtrip_and_endpoint_kind(
        minor in any::<u16>(),
        kind in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in prop::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        extensions in prop::collection::vec(
            (1_u16..=u16::MAX, prop::collection::vec(any::<u8>(), 0..16)),
            0..4,
        ),
        payload in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let frame = sample_frame(
            SCHEMA_MAJOR,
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
        );
        let wire = frame
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = FrameV1::decode(&wire)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &frame);

        match decoded.endpoint_kind() {
            Ok(fk) => prop_assert_eq!(fk.wire(), kind),
            Err(err) => {
                prop_assert_eq!(&err, &FrameError::UnknownKind(kind));
                prop_assert_eq!(err.code(), ErrorCode::UnknownType);
            }
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_trailing_bytes(
        sender in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 0..64),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
    ) {
        let reserved = sample_frame(
            SCHEMA_MAJOR,
            0,
            FrameKind::Direct.wire(),
            0,
            sender,
            None,
            0,
            0,
            0,
            vec![(0, vec![1, 2, 3])],
            payload.clone(),
        );
        let reserved_err = reserved.encode();
        prop_assert_eq!(&reserved_err, &Err(FrameError::ReservedExtension));
        if let Err(err) = &reserved_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        let valid = sample_frame(
            SCHEMA_MAJOR,
            0,
            FrameKind::Control.wire(),
            0,
            sender,
            None,
            1,
            2,
            3,
            Vec::new(),
            payload,
        );
        let mut wire = valid
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let extra_len = trailing.len();
        wire.extend_from_slice(&trailing);
        let trail_res = FrameV1::decode(&wire);
        prop_assert_eq!(&trail_res, &Err(FrameError::Trailing(extra_len)));
        if let Err(err) = &trail_res {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_v1_rejects_unsupported_major_and_duplicate_extension_lookup(
        bad_major in any::<u16>(),
        ext_key in 1_u16..=u16::MAX,
        ext_val_a in prop::collection::vec(any::<u8>(), 0..16),
        ext_val_b in prop::collection::vec(any::<u8>(), 0..16),
        sender in any::<[u8; 32]>(),
    ) {
        prop_assume!(bad_major != SCHEMA_MAJOR);

        let wrong_major = sample_frame(
            bad_major,
            0,
            FrameKind::Direct.wire(),
            0,
            sender,
            None,
            0,
            0,
            0,
            Vec::new(),
            Vec::new(),
        );
        let wire = wrong_major
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = FrameV1::decode(&wire);
        prop_assert_eq!(&decoded, &Err(FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = &decoded {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }

        let unique_ext = sample_frame(
            SCHEMA_MAJOR,
            0,
            FrameKind::Direct.wire(),
            0,
            sender,
            None,
            0,
            0,
            0,
            vec![(ext_key, ext_val_a.clone())],
            Vec::new(),
        );
        prop_assert_eq!(unique_ext.extension(ext_key), Ok(Some(ext_val_a.as_slice())));
        let absent_key = if ext_key == u16::MAX { 1 } else { ext_key + 1 };
        prop_assert_eq!(unique_ext.extension(absent_key), Ok(None));

        let dup_ext = sample_frame(
            SCHEMA_MAJOR,
            0,
            FrameKind::Direct.wire(),
            0,
            sender,
            None,
            0,
            0,
            0,
            vec![(ext_key, ext_val_a), (ext_key, ext_val_b)],
            Vec::new(),
        );
        prop_assert!(matches!(dup_ext.extension(ext_key), Err(FrameError::Malformed(_))));
    }

    #[test]
    fn oversized_frame_error_maps_to_oversized_code(
        len in (MAX_FRAME_BYTES + 1)..(MAX_FRAME_BYTES + 4096),
    ) {
        let err = FrameError::Oversized(len);
        prop_assert_eq!(err.code(), ErrorCode::OversizedFrame);
        let carrier_err = FrameError::OversizedCarrier {
            length: len,
            limit: MAX_FRAME_BYTES,
        };
        prop_assert_eq!(carrier_err.code(), ErrorCode::OversizedFrame);
    }
}
