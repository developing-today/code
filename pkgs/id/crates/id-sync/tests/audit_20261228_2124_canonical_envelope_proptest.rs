#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based and boundary tests for [`id_sync::canonical_envelope`]
//! (ID-ENV/1 canonical encoding, signatures, capability attenuation,
//! reply-route anti-reflection binding, and carrier security floors).

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CapabilityChainV1, CanonicalEnvelopeV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor, open_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9_-]{1,20}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_body_kind() -> impl Strategy<Value = BodyKindV1> {
    prop_oneof![
        Just(BodyKindV1::WorldAction),
        Just(BodyKindV1::JournalAppend),
        Just(BodyKindV1::CapDelegate),
        Just(BodyKindV1::CapRevoke),
        Just(BodyKindV1::SyncRange),
        Just(BodyKindV1::ReceiptAck),
    ]
}

fn arb_payload() -> impl Strategy<Value = PayloadV1> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..128).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(blake3, len)| PayloadV1::BlobRef {
            blake3,
            len,
        }),
    ]
}

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(r"[a-z]{2,8}\.[a-z]{2,8}", 1..6)
        .prop_map(|set| set.into_iter().collect())
}

fn arb_registered_adapter() -> impl Strategy<Value = (&'static str, u8)> {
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

fn base_frame(sender: [u8; 32]) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id: 0,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_reply_route_encode_decode_roundtrip_and_trailing_rejection(
        (adapter, tier) in arb_registered_adapter(),
        address in prop::collection::vec(any::<u8>(), 0..48),
        correlation in proptest::option::of(prop::collection::vec(any::<u8>(), 0..24)),
        extra in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address,
            min_security_tier: tier,
            correlation,
        };
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash().unwrap(), route.hash().unwrap());
        prop_assert!(check_reply_route_floor(&route).is_ok());

        let mut trailing = encoded;
        trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn prop_canonical_envelope_sign_encode_decode_verify_and_frame_roundtrip(
        issuer_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        scope in arb_sorted_scope(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        replay_nonce in any::<u64>(),
        (adapter, tier) in arb_registered_adapter(),
        address in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address,
            min_security_tier: tier,
            correlation: None,
        };
        let route_hash = route.hash().unwrap();

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash: Some(route_hash),
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: scope,
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload,
        };

        let env = fields.sign(&key).unwrap();
        env.verify().unwrap();

        let bytes = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        let frame_bytes = env.to_frame(base_frame(issuer), Some(&route)).unwrap();
        let (opened_env, opened_route) = open_frame(&frame_bytes).unwrap();
        prop_assert_eq!(opened_env, env);
        prop_assert_eq!(opened_route, Some(route));
    }

    #[test]
    fn prop_capability_chain_enforces_monotonic_attenuation(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        root_expiry in 100u64..10_000,
        delta in 1u64..100,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let root_id = root_key.verifying_key().to_bytes();
        let mid_id = mid_key.verifying_key().to_bytes();

        // Valid narrowing delegation: subset of scope and earlier-or-equal expiry.
        let mut valid_chain = CapabilityChainV1 {
            root_issuer: root_id,
            root_scope: vec!["chat.read".to_owned(), "chat.write".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        valid_chain
            .delegate(
                &root_key,
                mid_id,
                vec!["chat.read".to_owned()],
                root_expiry - delta.min(root_expiry - 1),
            )
            .unwrap();
        prop_assert_eq!(valid_chain.holder(), mid_id);
        prop_assert_eq!(valid_chain.effective_scope(), &["chat.read".to_owned()]);
        prop_assert_eq!(valid_chain.cap_ids().unwrap().len(), 2);
        valid_chain.verify().unwrap();

        // Scope widening must be rejected on verify.
        let mut widening_chain = CapabilityChainV1 {
            root_issuer: root_id,
            root_scope: vec!["chat.read".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        widening_chain
            .delegate(
                &root_key,
                mid_id,
                vec!["chat.admin".to_owned(), "chat.read".to_owned()],
                root_expiry,
            )
            .unwrap();
        prop_assert!(matches!(
            widening_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));

        // Expiry outliving parent must be rejected on verify.
        let mut outliving_chain = CapabilityChainV1 {
            root_issuer: root_id,
            root_scope: vec!["chat.read".to_owned()],
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        outliving_chain
            .delegate(
                &root_key,
                mid_id,
                vec!["chat.read".to_owned()],
                root_expiry.saturating_add(delta),
            )
            .unwrap();
        prop_assert!(matches!(
            outliving_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));
    }

    #[test]
    fn prop_carrier_floor_checks_fail_closed_and_respect_encryption(
        (adapter, tier) in arb_registered_adapter(),
        required in 0u8..=4,
        encrypted in any::<bool>(),
    ) {
        let res = check_carrier_floor(adapter, required, encrypted);
        let expected_effective = if encrypted { tier.max(3) } else { tier };
        if expected_effective >= required {
            prop_assert_eq!(res.unwrap(), expected_effective);
        } else {
            prop_assert_eq!(
                res.unwrap_err(),
                EnvelopeError::CarrierDowngrade {
                    carrier: adapter.to_owned(),
                    tier,
                    required,
                }
            );
        }
    }
}

#[test]
fn unknown_carrier_and_reply_route_mismatch_are_refused() {
    assert_eq!(
        check_carrier_floor("unknown-carrier", 1, true).unwrap_err(),
        EnvelopeError::UnknownCarrier("unknown-carrier".to_owned())
    );

    let key = SigningKey::from_bytes(&[5u8; 32]);
    let issuer = key.verifying_key().to_bytes();
    let committed_route = ReplyRouteV1 {
        adapter: "wss".to_owned(),
        address: b"wss://a.example".to_vec(),
        min_security_tier: 2,
        correlation: None,
    };
    let wrong_route = ReplyRouteV1 {
        adapter: "wss".to_owned(),
        address: b"wss://b.example".to_vec(),
        min_security_tier: 2,
        correlation: None,
    };

    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id: [1u8; 16],
        issuer,
        audience: AudienceV1::World([2u8; 32]),
        reply_route_hash: Some(committed_route.hash().unwrap()),
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.say".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        },
        body_kind: BodyKindV1::WorldAction,
        journal_link: Some(JournalLinkV1 {
            start_id: [0u8; 32],
            prev_hash: [0u8; 32],
            seq: 0,
        }),
        not_before_ms: 0,
        expires_at_ms: 0,
        replay_nonce: 0,
        payload: PayloadV1::Inline(b"ping".to_vec()),
    };
    let env = fields.sign(&key).unwrap();

    assert!(matches!(
        env.to_frame(base_frame(issuer), Some(&wrong_route)),
        Err(EnvelopeError::ReplyRoute(_))
    ));
    assert!(matches!(
        env.to_frame(base_frame(issuer), None),
        Err(EnvelopeError::ReplyRoute(_))
    ));
}
