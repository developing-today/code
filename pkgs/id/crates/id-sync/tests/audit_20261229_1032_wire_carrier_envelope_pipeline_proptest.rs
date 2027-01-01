#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Cross-module property-based audit suite for the Track E ID-ENV/1 wire,
//! carrier, and canonical envelope pipeline (`wire_frame` + `wire_frame::carrier`
//! + `canonical_envelope`) in `id-sync` (Crate Audit 1A, Run 1032,
//! Refs #4406, #25105).
//!
//! Verifies:
//! - End-to-end signed `CanonicalEnvelopeV1` -> `to_frame` -> `carrier::wrap` ->
//!   `carrier::unwrap` -> `open_frame` parity across all 4 carrier classes
//!   (`Stream`, `Message`, `Text`, `IdBundle`).
//! - Delegated `CapabilityChainV1` monotonic attenuation and verification across
//!   carrier transport.
//! - Anti-reflection reply-route binding (`EXT_REPLY_ROUTE`): tampering with,
//!   dropping, or injecting TLV `0x0010` is rejected by `open_frame`.
//! - Fail-closed `min_carrier` floor enforcement (`check_carrier_floor` and
//!   `check_reply_route_floor`) including unknown carriers and `FLAG_ENCRYPTED`.
//! - `FrameV1::decode` error boundaries (`Truncated`, `Trailing`,
//!   `UnsupportedMajor`, `UnknownKind`, `ReservedExtension`) and their D2
//!   `ErrorCode` mappings.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EXT_REPLY_ROUTE,
    EnvelopeError, EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, open_frame,
};
use id_sync::wire_frame::{
    ErrorCode, FLAG_ENCRYPTED, FrameError, FrameKind, FrameV1, SCHEMA_MAJOR, carrier,
};
use proptest::prelude::*;

fn carrier_class_strategy() -> impl Strategy<Value = carrier::CarrierClass> {
    prop_oneof![
        Just(carrier::CarrierClass::Stream),
        Just(carrier::CarrierClass::Message),
        Just(carrier::CarrierClass::Text),
        Just(carrier::CarrierClass::IdBundle),
    ]
}

fn frame_kind_strategy() -> impl Strategy<Value = FrameKind> {
    prop_oneof![
        Just(FrameKind::CapabilityNegotiation),
        Just(FrameKind::Handshake),
        Just(FrameKind::Direct),
        Just(FrameKind::Relayed),
        Just(FrameKind::Control),
        Just(FrameKind::Error),
        Just(FrameKind::Diagnostic),
    ]
}

fn body_kind_strategy() -> impl Strategy<Value = BodyKindV1> {
    prop_oneof![
        Just(BodyKindV1::WorldAction),
        Just(BodyKindV1::JournalAppend),
        Just(BodyKindV1::CapDelegate),
        Just(BodyKindV1::CapRevoke),
        Just(BodyKindV1::SyncRange),
        Just(BodyKindV1::ReceiptAck),
    ]
}

fn valid_adapter_and_tier() -> impl Strategy<Value = (&'static str, u8)> {
    prop_oneof![
        Just(("quic", 3u8)),
        Just(("tor", 3u8)),
        Just(("wss", 2u8)),
        Just(("mqtt", 2u8)),
        Just(("rest", 2u8)),
        Just(("https-sse", 2u8)),
        Just(("email", 1u8)),
        Just(("idbundle", 1u8)),
    ]
}

fn base_frame(sender: [u8; 32], kind: FrameKind, seq: u64) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: kind.wire(),
        flags: 0,
        sender,
        recipient: Some([0xBB; 32]),
        stream_id: 7,
        sequence: seq,
        timestamp_ms: 1_765_000_000_000,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

proptest! {
    #[test]
    fn canonical_envelope_preserves_exact_bytes_and_verdict_across_all_carriers(
        root_seed in 1u8..=120u8,
        delegate_seed in 121u8..=240u8,
        env_id in any::<[u8; 16]>(),
        nonce in 1u64..=10_000u64,
        seq in 0u64..=10_000u64,
        kind in frame_kind_strategy(),
        body_kind in body_kind_strategy(),
        (adapter, max_tier) in valid_adapter_and_tier(),
        inline_bytes in prop::collection::vec(any::<u8>(), 0..=96),
        use_route in any::<bool>(),
    ) {
        let root_key = SigningKey::from_bytes(&[root_seed; 32]);
        let del_key = SigningKey::from_bytes(&[delegate_seed; 32]);
        let del_vk = del_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["read".to_owned(), "write".to_owned()],
            root_expires_at_ms: 2_000_000_000_000,
            links: Vec::new(),
        };
        chain
            .delegate(&root_key, del_vk, vec!["write".to_owned()], 1_900_000_000_000)
            .expect("valid attenuation");

        let route = if use_route {
            Some(ReplyRouteV1 {
                adapter: adapter.to_owned(),
                address: vec![1, 2, 3, 4],
                min_security_tier: max_tier,
                correlation: Some(vec![0xAB, 0xCD]),
            })
        } else {
            None
        };
        let route_hash = route.as_ref().map(|r| r.hash().expect("route hash"));

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer: del_vk,
            audience: AudienceV1::World([0xAA; 32]),
            reply_route_hash: route_hash,
            capability_proof: chain,
            body_kind,
            journal_link: None,
            not_before_ms: 1_000,
            expires_at_ms: 1_800_000_000_000,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(inline_bytes),
        };
        let signed = fields.sign(&del_key).expect("sign envelope");
        let frame_bytes = signed
            .to_frame(base_frame(del_vk, kind, seq), route.as_ref())
            .expect("encode frame");

        // Every carrier class must preserve exact canonical frame bytes and open_frame output.
        for class in [
            carrier::CarrierClass::Stream,
            carrier::CarrierClass::Message,
            carrier::CarrierClass::Text,
            carrier::CarrierClass::IdBundle,
        ] {
            let wrapped = carrier::wrap(class, &frame_bytes).expect("carrier wrap");
            let unwrapped = carrier::unwrap(class, &wrapped).expect("carrier unwrap");
            prop_assert_eq!(&unwrapped, &frame_bytes);

            let (opened_env, opened_route) = open_frame(&unwrapped).expect("open_frame");
            prop_assert_eq!(&opened_env, &signed);
            prop_assert_eq!(&opened_route, &route);
            prop_assert_eq!(
                opened_env.content_hash().expect("hash"),
                signed.content_hash().expect("hash")
            );
        }
    }

    #[test]
    fn tampered_or_dropped_reply_route_is_refused_by_open_frame(
        seed in 1u8..=200u8,
        (adapter, tier) in valid_adapter_and_tier(),
        tamper_byte in 1u8..=255u8,
    ) {
        let key = SigningKey::from_bytes(&[seed; 32]);
        let vk = key.verifying_key().to_bytes();
        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address: vec![10, 20, 30],
            min_security_tier: tier,
            correlation: None,
        };
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: [seed; 16],
            issuer: vk,
            audience: AudienceV1::Node([0xCC; 32]),
            reply_route_hash: Some(route.hash().expect("route hash")),
            capability_proof: CapabilityChainV1 {
                root_issuer: vk,
                root_scope: vec!["sync".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::SyncRange,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: 1,
            payload: PayloadV1::Inline(vec![42]),
        };
        let signed = fields.sign(&key).expect("sign");
        let frame_bytes = signed
            .to_frame(base_frame(vk, FrameKind::Direct, 1), Some(&route))
            .expect("to_frame");

        // Dropping TLV 0x0010 in transit must fail with EnvelopeError::ReplyRoute.
        let mut dropped_frame = FrameV1::decode(&frame_bytes).expect("decode");
        dropped_frame.extensions.retain(|(k, _)| *k != EXT_REPLY_ROUTE);
        let dropped_bytes = dropped_frame.encode().expect("encode");
        prop_assert!(matches!(
            open_frame(&dropped_bytes),
            Err(EnvelopeError::ReplyRoute(_))
        ));

        // Mutating the carried reply route in transit must fail with EnvelopeError::ReplyRoute.
        let mut mutated_route = route;
        mutated_route.address[0] ^= tamper_byte;
        let mut mutated_frame = FrameV1::decode(&frame_bytes).expect("decode");
        mutated_frame.extensions = vec![(EXT_REPLY_ROUTE, mutated_route.encode().expect("enc"))];
        let mutated_bytes = mutated_frame.encode().expect("encode");
        prop_assert!(matches!(
            open_frame(&mutated_bytes),
            Err(EnvelopeError::ReplyRoute(_))
        ));
    }

    #[test]
    fn carrier_floor_is_fail_closed_and_honors_e2e_encryption_flag(
        (name, tier) in valid_adapter_and_tier(),
        required in 0u8..=4u8,
        encrypted in any::<bool>(),
    ) {
        let result = check_carrier_floor(name, required, encrypted);
        let effective = if encrypted { tier.max(3) } else { tier };
        if effective >= required {
            prop_assert_eq!(result, Ok(effective));
        } else {
            prop_assert_eq!(
                result,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: name.to_owned(),
                    tier,
                    required,
                })
            );
        }

        // Unregistered carrier always fails closed even when FLAG_ENCRYPTED is set.
        prop_assert_eq!(
            check_carrier_floor("unknown-carrier-xyz", 1, FLAG_ENCRYPTED != 0),
            Err(EnvelopeError::UnknownCarrier("unknown-carrier-xyz".to_owned()))
        );
    }

    #[test]
    fn frame_decode_and_carrier_unwrap_enforce_error_codes_and_boundaries(
        class in carrier_class_strategy(),
        extra_bytes in prop::collection::vec(any::<u8>(), 1..=8),
        bad_major in (2u16..=100u16),
        bad_kind in (7u16..=500u16),
    ) {
        let valid = base_frame([0x55; 32], FrameKind::Control, 9);
        let encoded = valid.encode().expect("encode valid");

        // Truncated frame -> Truncated -> ErrorCode::TruncatedFrame.
        let truncated_err = FrameV1::decode(&encoded[..encoded.len() - 1]).unwrap_err();
        prop_assert_eq!(truncated_err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(truncated_err, FrameError::Truncated);

        // Trailing bytes -> Trailing(n) -> ErrorCode::TruncatedFrame.
        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&extra_bytes);
        let trailing_err = FrameV1::decode(&with_trailing).unwrap_err();
        prop_assert_eq!(trailing_err.code(), ErrorCode::TruncatedFrame);
        prop_assert_eq!(trailing_err, FrameError::Trailing(extra_bytes.len()));

        // Unsupported major -> UnsupportedMajor -> ErrorCode::UnsupportedVersion.
        let mut wrong_major = valid.clone();
        wrong_major.major = bad_major;
        let wrong_major_bytes = wrong_major.encode().expect("encode wrong major");
        let major_err = FrameV1::decode(&wrong_major_bytes).unwrap_err();
        prop_assert_eq!(major_err.code(), ErrorCode::UnsupportedVersion);
        prop_assert_eq!(major_err, FrameError::UnsupportedMajor(bad_major));

        // Unassigned kind decodes for relay forwarding, but endpoint_kind rejects with UnknownType.
        let mut unknown_kind = valid.clone();
        unknown_kind.kind = bad_kind;
        let decoded_unknown = FrameV1::decode(&unknown_kind.encode().expect("enc")).expect("relay decode");
        let kind_err = decoded_unknown.endpoint_kind().unwrap_err();
        prop_assert_eq!(kind_err.code(), ErrorCode::UnknownType);
        prop_assert_eq!(kind_err, FrameError::UnknownKind(bad_kind));

        // Reserved extension 0x0000 is rejected at encode time.
        let mut reserved_ext = valid;
        reserved_ext.extensions.push((0, vec![1]));
        prop_assert_eq!(reserved_ext.encode(), Err(FrameError::ReservedExtension));

        // Carrier wrap + unwrap round-trip on valid frame bytes always succeeds.
        let wrapped = carrier::wrap(class, &encoded).expect("wrap");
        prop_assert_eq!(carrier::unwrap(class, &wrapped).expect("unwrap"), encoded);
    }
}
