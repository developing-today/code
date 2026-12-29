#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Property-based tests for `wire_frame` (framing, extensions, carriers)
//! and `federation::record_join` (Crate Audit 1A `id-sync`).

use ed25519_dalek::SigningKey;
use id_core::graph::record::GraphRecord;
use id_core::graph::term::{Term, Triple};
use id_core::signed_envelope::LogicalGraphId;
use id_sync::federation::record_join::{JoinRefusal, check_join, is_joined_record};
use id_sync::wire_frame::carrier::{CarrierClass, class_of, security_tier_of, unwrap, wrap};
use id_sync::wire_frame::{
    ErrorCode, FrameError, FrameKind, FrameV1, MAX_FRAME_BYTES, SCHEMA_MAJOR,
};
use proptest::prelude::*;

fn frame_strategy() -> impl Strategy<Value = FrameV1> {
    (
        0_u16..10,
        0_u16..=6,
        any::<u8>(),
        any::<[u8; 32]>(),
        prop::option::of(any::<[u8; 32]>()),
        any::<u64>(),
        any::<u64>(),
        any::<u64>(),
        prop::collection::vec(
            (1_u16..500, prop::collection::vec(any::<u8>(), 0..32)),
            0..4,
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
            )| {
                FrameV1 {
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
                }
            },
        )
}

proptest! {
    /// `FrameKind::from_wire(k.wire()) == Some(k)` for all assigned kinds,
    /// and unassigned values (`>= 7`) return `None`.
    #[test]
    fn frame_kind_wire_bijection_and_unassigned_rejection(raw in 7_u16..=u16::MAX) {
        let all = [
            FrameKind::CapabilityNegotiation,
            FrameKind::Handshake,
            FrameKind::Direct,
            FrameKind::Relayed,
            FrameKind::Control,
            FrameKind::Error,
            FrameKind::Diagnostic,
        ];
        for kind in all {
            prop_assert_eq!(FrameKind::from_wire(kind.wire()), Some(kind));
        }
        prop_assert_eq!(FrameKind::from_wire(raw), None);
    }

    /// `FrameV1::encode`/`decode` round-trips arbitrarily structured v1 frames,
    /// rejects reserved extension `0x0000`, trailing bytes, unsupported majors,
    /// and duplicate extension lookups.
    #[test]
    fn frame_v1_roundtrip_and_error_paths(
        frame in frame_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..16),
        bad_major in (2_u16..100),
    ) {
        let encoded = frame.encode().expect("valid v1 frame must encode");
        let decoded = FrameV1::decode(&encoded).expect("canonical bytes must decode");
        prop_assert_eq!(&decoded, &frame);
        prop_assert!(decoded.endpoint_kind().is_ok());

        // Trailing bytes are rejected with ErrorCode::TruncatedFrame.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        let err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(err, FrameError::Trailing(trailing.len()));

        // Truncated bytes are rejected cleanly without panicking.
        if !encoded.is_empty() {
            let trunc = FrameV1::decode(&encoded[..encoded.len() - 1]).unwrap_err();
            prop_assert_eq!(trunc.code(), ErrorCode::TruncatedFrame);
        }

        // Unsupported major fails with UnsupportedMajor -> UnsupportedVersion.
        let mut bad_major_frame = frame.clone();
        bad_major_frame.major = bad_major;
        let bad_major_bytes = bad_major_frame.encode().unwrap();
        let major_err = FrameV1::decode(&bad_major_bytes).unwrap_err();
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);
        prop_assert_eq!(major_err, FrameError::UnsupportedMajor(bad_major));

        // Reserved extension type 0x0000 is refused on encode.
        let mut reserved = frame.clone();
        reserved.extensions.push((0, vec![1, 2, 3]));
        prop_assert_eq!(reserved.encode(), Err(FrameError::ReservedExtension));

        // Duplicate extension type fails `extension(kind)` lookup.
        let mut dup = frame;
        dup.extensions.push((0x0777, vec![1]));
        dup.extensions.push((0x0777, vec![2]));
        prop_assert!(matches!(dup.extension(0x0777), Err(FrameError::Malformed(_))));
    }

    /// `wire_frame::carrier::wrap`/`unwrap` preserves exact frame bytes across
    /// all four `CarrierClass` variants (`Stream`, `Message`, `Text`, `IdBundle`)
    /// and rejects oversized or truncated carrier units.
    #[test]
    fn carrier_wrap_unwrap_roundtrip_all_classes(frame in frame_strategy()) {
        let encoded = frame.encode().unwrap();
        for class in [
            CarrierClass::Stream,
            CarrierClass::Message,
            CarrierClass::Text,
            CarrierClass::IdBundle,
        ] {
            let wrapped = wrap(class, &encoded).unwrap();
            let recovered = unwrap(class, &wrapped).unwrap();
            prop_assert_eq!(&recovered, &encoded);
        }

        // Stream carrier rejects truncated prefix or trailing byte.
        let stream_unit = wrap(CarrierClass::Stream, &encoded).unwrap();
        prop_assert_eq!(unwrap(CarrierClass::Stream, &stream_unit[..3]), Err(FrameError::Truncated));
        let mut stream_trailing = stream_unit;
        stream_trailing.push(0xaa);
        prop_assert_eq!(unwrap(CarrierClass::Stream, &stream_trailing), Err(FrameError::Trailing(1)));

        // Text carrier rejects invalid base64url bytes.
        prop_assert!(matches!(
            unwrap(CarrierClass::Text, b"!!!not-base64url!!!"),
            Err(FrameError::Malformed(_))
        ));

        // Oversized length prefix on Stream carrier is rejected before allocation.
        let oversized_len = ((MAX_FRAME_BYTES as u32) + 1).to_be_bytes();
        prop_assert_eq!(
            unwrap(CarrierClass::Stream, &oversized_len),
            Err(FrameError::Oversized(MAX_FRAME_BYTES + 1))
        );
    }

    /// Registered carrier class and security tier tables fail closed on unknown names.
    #[test]
    fn carrier_registry_unknown_fails_closed(name in "[a-z0-9_-]{12,24}") {
        prop_assert_eq!(class_of("quic"), Some(CarrierClass::Stream));
        prop_assert_eq!(class_of("wss"), Some(CarrierClass::Message));
        prop_assert_eq!(class_of("rest"), Some(CarrierClass::Text));
        prop_assert_eq!(class_of("idbundle"), Some(CarrierClass::IdBundle));
        prop_assert_eq!(security_tier_of("quic"), Some(3));
        prop_assert_eq!(security_tier_of("wss"), Some(2));
        prop_assert_eq!(security_tier_of("idbundle"), Some(1));
        prop_assert_eq!(class_of(&name), None);
        prop_assert_eq!(security_tier_of(&name), None);
    }

    /// `federation::record_join::check_join` admits genuine joined records and
    /// refuses event-id, object-id, signer, and corrupted-body mismatches cleanly.
    #[test]
    fn record_join_admits_valid_and_refuses_mismatches(
        seed in any::<[u8; 32]>(),
        graph_bytes in any::<[u8; 32]>(),
        wrong_graph in any::<[u8; 32]>(),
        wrong_key in any::<[u8; 32]>(),
        payload_val in prop::collection::vec(any::<u8>(), 1..64),
    ) {
        prop_assume!(graph_bytes != wrong_graph);
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();
        prop_assume!(vk != wrong_key);

        let record = GraphRecord::new(
            LogicalGraphId::new(graph_bytes),
            vec![Triple::new(
                Term::typed(1, b"urn:audit:node".to_vec()),
                Term::typed(2, b"payload".to_vec()),
                Term::typed(3, payload_val),
            )],
        );
        let signed = record
            .sign("namespace/audit", "auditor", &key)
            .expect("signing works");
        let bytes = signed
            .envelope
            .canonical_bytes()
            .expect("canonical bytes work");
        let event_id = *blake3::hash(&bytes).as_bytes();

        prop_assert!(is_joined_record(&event_id, &bytes));
        prop_assert_eq!(check_join(&event_id, &vk, &graph_bytes, &bytes), Ok(()));

        // Wrong object_id -> ObjectMismatch.
        prop_assert_eq!(
            check_join(&event_id, &vk, &wrong_graph, &bytes),
            Err(JoinRefusal::ObjectMismatch)
        );
        // Wrong verifying_key -> SignerMismatch.
        prop_assert_eq!(
            check_join(&event_id, &wrong_key, &graph_bytes, &bytes),
            Err(JoinRefusal::SignerMismatch)
        );
        // Wrong event_id -> EventIdMismatch.
        let mut wrong_event = event_id;
        wrong_event[0] ^= 0x01;
        prop_assert_eq!(
            check_join(&wrong_event, &vk, &graph_bytes, &bytes),
            Err(JoinRefusal::EventIdMismatch)
        );
        // Non-envelope body addressed by its own BLAKE3 digest -> BodyNotEnvelope.
        let raw = b"not-a-record-envelope";
        let raw_id = *blake3::hash(raw).as_bytes();
        prop_assert!(is_joined_record(&raw_id, raw));
        prop_assert_eq!(
            check_join(&raw_id, &vk, &graph_bytes, raw),
            Err(JoinRefusal::BodyNotEnvelope)
        );
    }
}
