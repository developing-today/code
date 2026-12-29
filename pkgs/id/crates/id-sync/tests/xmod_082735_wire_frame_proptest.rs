//! Property-based invariants for `id_sync::wire_frame` (#5808, #21548).
//!
//! Covers:
//! - `FrameV1::encode` / `FrameV1::decode` canonical round-trip, trailing-byte rejection,
//!   truncation rejection, and `endpoint_kind` / `FrameKind` wire bijection.
//! - Refusal of reserved extension type `0x0000`, unsupported schema majors, duplicate
//!   extension lookups, and non-canonical overlong varints.
//! - `carrier::wrap` / `carrier::unwrap` byte-for-byte identity across `Stream`, `Message`,
//!   `Text`, and `IdBundle`, plus stream length-prefix and text-armor error paths.
//! - `carrier::class_of` and `carrier::security_tier_of` registry contracts.

use anyhow::{Result, bail, ensure};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn arb_extension() -> impl Strategy<Value = (u16, Vec<u8>)> {
    (
        1u16..=u16::MAX,
        proptest::collection::vec(any::<u8>(), 0..=32),
    )
}

fn arb_valid_frame() -> impl Strategy<Value = FrameV1> {
    (
        any::<u16>(),
        any::<u16>(),
        any::<u8>(),
        any::<[u8; 32]>(),
        proptest::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        proptest::collection::vec(arb_extension(), 0..=4),
        proptest::collection::vec(any::<u8>(), 0..=256),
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
    fn frame_v1_encode_decode_roundtrip_trailing_and_truncation(
        frame in arb_valid_frame(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
        cut_ratio in 0usize..100usize,
    ) {
        let encoded = frame
            .encode()
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;
        let decoded = FrameV1::decode(&encoded)
            .map_err(|e| TestCaseError::fail(format!("decode failed: {e}")))?;
        prop_assert_eq!(&decoded, &frame);

        // Re-encoding a decoded frame is byte-for-byte identical.
        let reencoded = decoded
            .encode()
            .map_err(|e| TestCaseError::fail(format!("re-encode failed: {e}")))?;
        prop_assert_eq!(&reencoded, &encoded);

        // Trailing bytes are rejected with exact count and ErrorCode::TruncatedFrame.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let trailing_err = FrameV1::decode(&with_trailing);
        prop_assert_eq!(&trailing_err, &Err(FrameError::Trailing(trailing.len())));
        if let Err(err) = trailing_err {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }

        // Any strict prefix is rejected.
        let cut = cut_ratio % encoded.len();
        prop_assert!(FrameV1::decode(&encoded[..cut]).is_err());

        // Endpoint kind matches FrameKind::from_wire.
        match FrameKind::from_wire(frame.kind) {
            Some(expected) => {
                prop_assert_eq!(frame.endpoint_kind(), Ok(expected));
                prop_assert_eq!(expected.wire(), frame.kind);
            }
            None => {
                let kind_err = frame.endpoint_kind();
                prop_assert_eq!(&kind_err, &Err(FrameError::UnknownKind(frame.kind)));
                if let Err(err) = kind_err {
                    prop_assert_eq!(err.code(), ErrorCode::UnknownType);
                }
            }
        }
    }

    #[test]
    fn frame_v1_rejects_reserved_extension_and_unsupported_major(
        mut frame in arb_valid_frame(),
        bad_major in any::<u16>().prop_filter("non-v1 major", |m| *m != SCHEMA_MAJOR),
        ext_bytes in proptest::collection::vec(any::<u8>(), 0..=16),
    ) {
        // Unsupported major fails decode with UnsupportedMajor -> ErrorCode::UnsupportedVersion.
        let mut wrong_major = frame.clone();
        wrong_major.major = bad_major;
        let encoded_wrong = wrong_major
            .encode()
            .map_err(|e| TestCaseError::fail(format!("encode wrong major failed: {e}")))?;
        let dec = FrameV1::decode(&encoded_wrong);
        prop_assert_eq!(&dec, &Err(FrameError::UnsupportedMajor(bad_major)));
        if let Err(err) = dec {
            prop_assert_eq!(err.code(), ErrorCode::UnsupportedVersion);
        }

        // Extension type 0x0000 is refused on encode.
        frame.extensions.push((0, ext_bytes));
        let enc = frame.encode();
        prop_assert_eq!(&enc, &Err(FrameError::ReservedExtension));
        if let Err(err) = enc {
            prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        }
    }

    #[test]
    fn frame_v1_extension_lookup_handles_unique_absent_and_duplicate(
        mut frame in arb_valid_frame(),
        target_key in 1u16..=u16::MAX,
        absent_key in 1u16..=u16::MAX,
        val1 in proptest::collection::vec(any::<u8>(), 0..=16),
        val2 in proptest::collection::vec(any::<u8>(), 0..=16),
    ) {
        prop_assume!(target_key != absent_key);
        frame.extensions.retain(|(k, _)| *k != target_key && *k != absent_key);

        prop_assert_eq!(frame.extension(absent_key), Ok(None));

        frame.extensions.push((target_key, val1.clone()));
        prop_assert_eq!(frame.extension(target_key), Ok(Some(val1.as_slice())));

        frame.extensions.push((target_key, val2));
        prop_assert!(matches!(
            frame.extension(target_key),
            Err(FrameError::Malformed(_))
        ));
    }

    #[test]
    fn carrier_wrap_unwrap_preserves_frame_across_all_classes(
        frame in arb_valid_frame(),
        extra_byte in any::<u8>(),
    ) {
        let encoded = frame
            .encode()
            .map_err(|e| TestCaseError::fail(format!("encode failed: {e}")))?;

        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &encoded)
                .map_err(|e| TestCaseError::fail(format!("wrap {class:?} failed: {e}")))?;
            let recovered = carrier::unwrap(class, &wrapped)
                .map_err(|e| TestCaseError::fail(format!("unwrap {class:?} failed: {e}")))?;
            prop_assert_eq!(&recovered, &encoded);
        }

        // Stream framing error paths: trailing byte, truncation, and oversized prefix.
        let stream_unit = carrier::wrap(carrier::CarrierClass::Stream, &encoded)
            .map_err(|e| TestCaseError::fail(format!("stream wrap failed: {e}")))?;
        let mut stream_trailing = stream_unit.clone();
        stream_trailing.push(extra_byte);
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &stream_trailing),
            Err(FrameError::Trailing(1))
        );
        prop_assert_eq!(
            carrier::unwrap(
                carrier::CarrierClass::Stream,
                &stream_unit[..stream_unit.len().saturating_sub(1)]
            ),
            Err(FrameError::Truncated)
        );

        let mut bad_prefix = Vec::with_capacity(encoded.len().saturating_add(4));
        let over_len = u32::try_from(MAX_FRAME_BYTES.saturating_add(1))
            .map_err(|e| TestCaseError::fail(format!("u32 cast failed: {e}")))?;
        bad_prefix.extend_from_slice(&over_len.to_be_bytes());
        bad_prefix.extend_from_slice(&encoded);
        prop_assert_eq!(
            carrier::unwrap(carrier::CarrierClass::Stream, &bad_prefix),
            Err(FrameError::Oversized(MAX_FRAME_BYTES.saturating_add(1)))
        );

        // Text armor rejects invalid characters.
        let mut bad_text = carrier::wrap(carrier::CarrierClass::Text, &encoded)
            .map_err(|e| TestCaseError::fail(format!("text wrap failed: {e}")))?;
        bad_text.push(b'!');
        prop_assert!(matches!(
            carrier::unwrap(carrier::CarrierClass::Text, &bad_text),
            Err(FrameError::Malformed(_))
        ));
    }
}

#[test]
fn frame_kind_wire_bijection_and_unassigned() -> Result<()> {
    for value in 0u16..=6u16 {
        let Some(kind) = FrameKind::from_wire(value) else {
            bail!("expected FrameKind for wire value {value}");
        };
        ensure!(kind.wire() == value);
    }
    ensure!(FrameKind::from_wire(7).is_none());
    ensure!(FrameKind::from_wire(u16::MAX).is_none());
    Ok(())
}

#[test]
fn frame_v1_rejects_non_canonical_overlong_varint() -> Result<()> {
    let frame = FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender: [3; 32],
        recipient: None,
        stream_id: 0,
        sequence: 1,
        timestamp_ms: 0,
        extensions: Vec::new(),
        payload: b"hello".to_vec(),
    };
    let canonical = frame.encode()?;
    ensure!(canonical.first() == Some(&1u8));

    // Replace leading 1-byte varint `1` (`0x01`) with overlong 2-byte varint `[0x81, 0x00]`.
    let mut overlong = Vec::with_capacity(canonical.len().saturating_add(1));
    overlong.push(0x81);
    overlong.push(0x00);
    overlong.extend_from_slice(&canonical[1..]);

    let res = FrameV1::decode(&overlong);
    ensure!(res == Err(FrameError::NonCanonical));
    if let Err(err) = res {
        ensure!(err.code() == ErrorCode::TruncatedFrame);
    }
    Ok(())
}

#[test]
fn carrier_registry_class_and_security_tier_contracts() -> Result<()> {
    ensure!(carrier::class_of("quic") == Some(carrier::CarrierClass::Stream));
    ensure!(carrier::class_of("tor") == Some(carrier::CarrierClass::Stream));
    ensure!(carrier::class_of("wss") == Some(carrier::CarrierClass::Message));
    ensure!(carrier::class_of("mqtt") == Some(carrier::CarrierClass::Message));
    ensure!(carrier::class_of("rest") == Some(carrier::CarrierClass::Text));
    ensure!(carrier::class_of("email") == Some(carrier::CarrierClass::Text));
    ensure!(carrier::class_of("idbundle") == Some(carrier::CarrierClass::IdBundle));
    ensure!(carrier::class_of("unknown-carrier").is_none());

    ensure!(carrier::security_tier_of("quic") == Some(3));
    ensure!(carrier::security_tier_of("tor") == Some(3));
    ensure!(carrier::security_tier_of("wss") == Some(2));
    ensure!(carrier::security_tier_of("mqtt") == Some(2));
    ensure!(carrier::security_tier_of("rest") == Some(2));
    ensure!(carrier::security_tier_of("https-sse") == Some(2));
    ensure!(carrier::security_tier_of("email") == Some(1));
    ensure!(carrier::security_tier_of("idbundle") == Some(1));
    ensure!(carrier::security_tier_of("unknown-carrier").is_none());
    Ok(())
}
