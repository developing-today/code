//! Property-based tests for `id_sync::wire_frame` (#5808, #21548, #4406).

use id_sync::wire_frame::carrier::{self, CarrierClass};
use id_sync::wire_frame::{ErrorCode, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn make_frame(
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
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn proptest_frame_v1_canonical_encode_decode_roundtrip_and_trailing_rejection(
        minor in any::<u16>(),
        kind in 0u16..=16u16,
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        recipient in proptest::option::of(any::<[u8; 32]>()),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        timestamp_ms in any::<u64>(),
        ext_val_a in prop::collection::vec(any::<u8>(), 0..=16),
        ext_val_b in prop::collection::vec(any::<u8>(), 0..=16),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let extensions = vec![(1u16, ext_val_a.clone()), (2u16, ext_val_b.clone())];
        let frame = make_frame(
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

        let Ok(encoded) = frame.encode() else {
            prop_assert!(false, "valid FrameV1 must encode");
            return Ok(());
        };
        let Ok(decoded) = FrameV1::decode(&encoded) else {
            prop_assert!(false, "canonical FrameV1 bytes must decode");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &frame);
        prop_assert_eq!(decoded.extension(1), Ok(Some(ext_val_a.as_slice())));
        prop_assert_eq!(decoded.extension(2), Ok(Some(ext_val_b.as_slice())));
        prop_assert_eq!(decoded.extension(3), Ok(None));

        match FrameKind::from_wire(kind) {
            Some(expected) => prop_assert_eq!(decoded.endpoint_kind(), Ok(expected)),
            None => prop_assert_eq!(decoded.endpoint_kind(), Err(FrameError::UnknownKind(kind))),
        }

        // Trailing bytes are strictly refused with FrameError::Trailing(len).
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert_eq!(
            FrameV1::decode(&with_trailing),
            Err(FrameError::Trailing(trailing.len()))
        );

        // Any strict prefix is refused (never panics).
        if encoded.len() > 1 {
            let cut = encoded.len() / 2;
            prop_assert!(FrameV1::decode(&encoded[..cut]).is_err());
        }
    }

    #[test]
    fn proptest_frame_v1_reserved_extension_and_unsupported_major_refusals(
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        sender in any::<[u8; 32]>(),
        ext_bytes in prop::collection::vec(any::<u8>(), 0..=16),
        payload in prop::collection::vec(any::<u8>(), 0..=32),
    ) {
        let reserved = make_frame(
            SCHEMA_MAJOR,
            0,
            FrameKind::Direct.wire(),
            0,
            sender,
            None,
            0,
            0,
            0,
            vec![(0u16, ext_bytes)],
            payload.clone(),
        );
        let res_err = reserved.encode();
        prop_assert_eq!(res_err.as_ref().err(), Some(&FrameError::ReservedExtension));
        if let Err(err) = res_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        let wrong_major = make_frame(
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
            payload,
        );
        let Ok(encoded) = wrong_major.encode() else {
            prop_assert!(false, "frame with alternate major still encodes");
            return Ok(());
        };
        let dec_err = FrameV1::decode(&encoded);
        prop_assert_eq!(dec_err.as_ref().err(), Some(&FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = dec_err {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }
    }

    #[test]
    fn proptest_carrier_wrap_unwrap_roundtrip_across_all_classes(
        minor in any::<u16>(),
        flags in any::<u8>(),
        sender in any::<[u8; 32]>(),
        stream_id in any::<u64>(),
        sequence in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..=128),
    ) {
        let frame = make_frame(
            SCHEMA_MAJOR,
            minor,
            FrameKind::Relayed.wire(),
            flags,
            sender,
            None,
            stream_id,
            sequence,
            1_700_000_000_000,
            Vec::new(),
            payload,
        );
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
                prop_assert!(false, "carrier::wrap must succeed for {:?}", class);
                return Ok(());
            };
            let Ok(unwrapped) = carrier::unwrap(class, &wrapped) else {
                prop_assert!(false, "carrier::unwrap must succeed for {:?}", class);
                return Ok(());
            };
            prop_assert_eq!(&unwrapped, &encoded);
            prop_assert_eq!(FrameV1::decode(&unwrapped), Ok(frame.clone()));
        }
    }
}
