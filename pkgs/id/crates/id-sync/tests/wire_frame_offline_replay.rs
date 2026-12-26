//! Defensive offline-replay verification suite for `id_sync::wire_frame` (Refs #21548).
//!
//! Validates canonical #5808 postcard wire framing and Layer 1 carrier
//! contracts under offline replay: canonical encode/decode and non-minimal
//! varint rejection (`NonCanonical`), pre-parse `MAX_FRAME_BYTES` cap and
//! reserved extension `0x0000` refusal, relay-vs-endpoint `FrameKind` and
//! duplicate extension enforcement, `Stream`/`Message`/`Text`/`IdBundle`
//! carrier parity and tamper rejection, and fail-closed carrier registry
//! security-tier and D2 `ErrorCode` mappings.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_sync::wire_frame::{
    ErrorCode, FLAG_COMPRESSED, FLAG_ENCRYPTED, FLAG_FRAGMENTED, FrameError, FrameKind, FrameV1,
    MAX_FRAME_BYTES, SCHEMA_MAJOR, carrier,
};

fn sample_frame() -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: FLAG_ENCRYPTED,
        sender: [0x11; 32],
        recipient: Some([0x22; 32]),
        stream_id: 42,
        sequence: 7,
        timestamp_ms: 1_766_708_139_000,
        extensions: vec![(0x0001, b"route-a".to_vec())],
        payload: b"offline-replay-payload".to_vec(),
    }
}

#[test]
fn canonical_roundtrip_and_non_minimal_varint_rejection() {
    let frame = sample_frame();
    let encoded = frame.encode().unwrap();
    let decoded = FrameV1::decode(&encoded).unwrap();
    assert_eq!(decoded, frame);
    assert_eq!(decoded.endpoint_kind().unwrap(), FrameKind::Direct);

    // Replace canonical 1-byte varint major=1 (0x01) with non-minimal 2-byte
    // varint [0x81, 0x00]; postcard decodes major=1, so canonical re-encode check
    // must reject it as NonCanonical.
    assert_eq!(encoded[0], 0x01);
    let mut non_minimal = Vec::with_capacity(encoded.len() + 1);
    non_minimal.extend_from_slice(&[0x81, 0x00]);
    non_minimal.extend_from_slice(&encoded[1..]);
    assert_eq!(FrameV1::decode(&non_minimal), Err(FrameError::NonCanonical));

    // Trailing garbage and truncated buffers fail closed.
    let mut with_trailing = encoded.clone();
    with_trailing.extend_from_slice(&[0xde, 0xad]);
    assert_eq!(
        FrameV1::decode(&with_trailing),
        Err(FrameError::Trailing(2))
    );

    let truncated = &encoded[..encoded.len() - 1];
    assert_eq!(FrameV1::decode(truncated), Err(FrameError::Truncated));
}

#[test]
fn pre_parse_size_cap_reserved_extension_and_major_version_rejection() {
    let oversized_buf = vec![0u8; MAX_FRAME_BYTES + 1];
    assert_eq!(
        FrameV1::decode(&oversized_buf),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );

    let mut oversized_frame = sample_frame();
    oversized_frame.payload = vec![0xaa; MAX_FRAME_BYTES + 1];
    assert!(matches!(
        oversized_frame.encode(),
        Err(FrameError::Oversized(_))
    ));

    let mut reserved_ext = sample_frame();
    reserved_ext.extensions.push((0x0000, b"bad".to_vec()));
    assert_eq!(reserved_ext.encode(), Err(FrameError::ReservedExtension));

    let mut wrong_major = sample_frame();
    wrong_major.major = SCHEMA_MAJOR + 1;
    let wrong_major_bytes = wrong_major.encode().unwrap();
    assert_eq!(
        FrameV1::decode(&wrong_major_bytes),
        Err(FrameError::UnsupportedMajor(SCHEMA_MAJOR + 1))
    );
}

#[test]
fn relay_unknown_kind_forwarding_endpoint_refusal_and_duplicate_extension_rejection() {
    let mut relay_frame = sample_frame();
    relay_frame.kind = 999;
    relay_frame.flags = FLAG_COMPRESSED | FLAG_FRAGMENTED;
    relay_frame.extensions = vec![(0x0010, b"first".to_vec()), (0x0010, b"second".to_vec())];

    // Relays decode unknown kinds without refusing them.
    let wire = relay_frame.encode().unwrap();
    let decoded = FrameV1::decode(&wire).unwrap();
    assert_eq!(decoded.kind, 999);

    // Endpoints refuse unassigned kinds with UnknownKind -> UnknownType.
    let kind_err = decoded.endpoint_kind().unwrap_err();
    assert_eq!(kind_err, FrameError::UnknownKind(999));
    assert_eq!(kind_err.code(), ErrorCode::UnknownType);

    // Duplicate routing extension fails closed on lookup.
    assert!(matches!(
        decoded.extension(0x0010),
        Err(FrameError::Malformed(_))
    ));
    assert_eq!(decoded.extension(0x0099).unwrap(), None);
}

#[test]
fn stream_message_and_text_carrier_parity_and_tamper_rejection() {
    let canonical = sample_frame().encode().unwrap();

    for class in [
        carrier::CarrierClass::Stream,
        carrier::CarrierClass::Message,
        carrier::CarrierClass::Text,
    ] {
        let wrapped = carrier::wrap(class, &canonical).unwrap();
        let recovered = carrier::unwrap(class, &wrapped).unwrap();
        assert_eq!(recovered, canonical);
    }

    // Stream carrier rejects short header, oversized prefix, truncated body, and trailing byte.
    assert_eq!(
        carrier::unwrap(carrier::CarrierClass::Stream, &[0, 0, 1]),
        Err(FrameError::Truncated)
    );
    let oversized_len = u32::try_from(MAX_FRAME_BYTES + 1).unwrap().to_be_bytes();
    assert_eq!(
        carrier::unwrap(carrier::CarrierClass::Stream, &oversized_len),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );
    let mut stream_wrapped = carrier::wrap(carrier::CarrierClass::Stream, &canonical).unwrap();
    assert_eq!(
        carrier::unwrap(
            carrier::CarrierClass::Stream,
            &stream_wrapped[..stream_wrapped.len() - 1]
        ),
        Err(FrameError::Truncated)
    );
    stream_wrapped.push(0x00);
    assert_eq!(
        carrier::unwrap(carrier::CarrierClass::Stream, &stream_wrapped),
        Err(FrameError::Trailing(1))
    );

    // Text carrier rejects invalid base64url armor and padded strings.
    assert!(matches!(
        carrier::unwrap(carrier::CarrierClass::Text, b"not!valid!base64==="),
        Err(FrameError::Malformed(_))
    ));
    // Message carrier rejects oversized payloads.
    let huge = vec![0u8; MAX_FRAME_BYTES + 1];
    assert_eq!(
        carrier::unwrap(carrier::CarrierClass::Message, &huge),
        Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
    );
}

#[test]
fn idbundle_carrier_roundtrip_and_tampered_archive_rejection() {
    let canonical = sample_frame().encode().unwrap();
    let wrapped = carrier::wrap(carrier::CarrierClass::IdBundle, &canonical).unwrap();
    let recovered = carrier::unwrap(carrier::CarrierClass::IdBundle, &wrapped).unwrap();
    assert_eq!(recovered, canonical);

    // Flipping a byte in the wrapped IDBUNDLE/1 archive fails closed.
    let mut tampered = wrapped.clone();
    let mid = tampered.len() / 2;
    tampered[mid] ^= 0xff;
    assert!(matches!(
        carrier::unwrap(carrier::CarrierClass::IdBundle, &tampered),
        Err(FrameError::Malformed(_))
    ));

    // Wrapping a non-decodable frame into IdBundle fails closed.
    assert!(carrier::wrap(carrier::CarrierClass::IdBundle, &[0xff, 0xff]).is_err());
    assert_eq!(carrier::IDBUNDLE_FRAME_ENTRY, "id-env/1/frame.bin");
    assert_eq!(
        carrier::IDBUNDLE_FRAME_MEDIA_TYPE,
        "application/vnd.id-env.v1-frame"
    );
}

#[test]
fn carrier_registry_security_tiers_and_error_code_mapping_fail_closed() {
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
    assert_eq!(carrier::class_of("plaintext-udp"), None);

    assert_eq!(carrier::security_tier_of("quic"), Some(3));
    assert_eq!(carrier::security_tier_of("tor"), Some(3));
    assert_eq!(carrier::security_tier_of("wss"), Some(2));
    assert_eq!(carrier::security_tier_of("https-sse"), Some(2));
    assert_eq!(carrier::security_tier_of("email"), Some(1));
    assert_eq!(carrier::security_tier_of("idbundle"), Some(1));
    assert_eq!(carrier::security_tier_of("unknown-carrier"), None);

    assert_eq!(FrameError::Oversized(1).code(), ErrorCode::OversizedFrame);
    assert_eq!(
        FrameError::UnsupportedMajor(2).code(),
        ErrorCode::UnsupportedVersion
    );
    assert_eq!(FrameError::UnknownKind(99).code(), ErrorCode::UnknownType);
    assert_eq!(FrameError::NonCanonical.code(), ErrorCode::TruncatedFrame);
    assert_eq!(
        FrameError::ReservedExtension.code(),
        ErrorCode::TruncatedFrame
    );
}
