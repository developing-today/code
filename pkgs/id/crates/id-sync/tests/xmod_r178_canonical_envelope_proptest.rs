//! Property-based tests for `id_sync::canonical_envelope` (Run 178, Refs #21548, #5808).

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, check_reply_route_floor,
};
use proptest::prelude::*;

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

fn audience_strategy() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,24}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn payload_strategy() -> impl Strategy<Value = PayloadV1> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=128).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn reply_route_strategy() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9-]{1,20}",
        prop::collection::vec(any::<u8>(), 0..=64),
        0_u8..=4_u8,
        prop::option::of(prop::collection::vec(any::<u8>(), 0..=32)),
    )
        .prop_map(
            |(adapter, address, min_security_tier, correlation)| ReplyRouteV1 {
                adapter,
                address,
                min_security_tier,
                correlation,
            },
        )
}

proptest! {
    #[test]
    fn reply_route_canonical_roundtrip_and_trailing_byte_rejection(
        route in reply_route_strategy(),
        trailing in any::<u8>(),
    ) {
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode should succeed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode should round-trip"));
        };
        prop_assert_eq!(&decoded, &route);

        let Ok(hash_a) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash should succeed"));
        };
        let Ok(hash_b) = decoded.hash() else {
            return Err(TestCaseError::fail("decoded ReplyRouteV1::hash should succeed"));
        };
        prop_assert_eq!(hash_a, hash_b);

        let mut with_trailing = encoded;
        with_trailing.push(trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn capability_chain_monotonic_attenuation_and_widening_rejection(
        root_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        root_expiry in 1_000_u64..=10_000_000_u64,
        delta in 0_u64..=999_u64,
        keep_second in any::<bool>(),
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let delegate_pub = delegate_key.verifying_key().to_bytes();

        let root_scope = vec!["cap.read".to_owned(), "cap.write".to_owned()];
        let child_scope = if keep_second {
            vec!["cap.read".to_owned(), "cap.write".to_owned()]
        } else {
            vec!["cap.read".to_owned()]
        };
        let child_expiry = root_expiry - delta;

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope,
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let Ok(()) = chain.delegate(&root_key, delegate_pub, child_scope.clone(), child_expiry) else {
            return Err(TestCaseError::fail("delegate by current holder should succeed"));
        };
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), delegate_pub);
        prop_assert_eq!(chain.effective_scope(), child_scope.as_slice());

        let Ok(ids) = chain.cap_ids() else {
            return Err(TestCaseError::fail("cap_ids should succeed"));
        };
        prop_assert_eq!(ids.len(), 2);

        // Widening scope beyond parent must be rejected.
        let mut widened_scope = chain.clone();
        widened_scope.links[0].scope = vec!["cap.admin".to_owned(), "cap.read".to_owned()];
        prop_assert!(matches!(widened_scope.verify(), Err(EnvelopeError::Chain(_))));

        // Extending expiry beyond parent must be rejected.
        let mut widened_expiry = chain;
        widened_expiry.links[0].expires_at_ms = root_expiry + 1;
        prop_assert!(matches!(widened_expiry.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_roundtrip(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in audience_strategy(),
        body_kind in body_kind_strategy(),
        payload in payload_strategy(),
        replay_nonce in any::<u64>(),
        route in prop::option::of(reply_route_strategy()),
        sig_flip_idx in 0_usize..64_usize,
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let issuer = signing_key.verifying_key().to_bytes();

        let reply_route_hash = match &route {
            Some(r) => match r.hash() {
                Ok(h) => Some(h),
                Err(_) => return Err(TestCaseError::fail("route.hash() should succeed")),
            },
            None => None,
        };

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["cap.read".to_owned()],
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

        let Ok(env) = fields.sign(&signing_key) else {
            return Err(TestCaseError::fail("EnvelopeFieldsV1::sign should succeed"));
        };
        prop_assert!(env.verify().is_ok());

        let Ok(encoded) = env.encode() else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::encode should succeed"));
        };
        let Ok(decoded) = CanonicalEnvelopeV1::decode(&encoded) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::decode should round-trip"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let Ok(h1) = env.content_hash() else {
            return Err(TestCaseError::fail("content_hash should succeed"));
        };
        let Ok(h2) = decoded.content_hash() else {
            return Err(TestCaseError::fail("decoded content_hash should succeed"));
        };
        prop_assert_eq!(h1, h2);

        // Trailing bytes must be rejected.
        let mut with_trailing = encoded;
        with_trailing.push(0x00);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        // Flipping any signature bit must fail verification.
        let mut bad_sig = env.clone();
        bad_sig.signature.0[sig_flip_idx] ^= 0x01;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version must fail with UnsupportedVersion.
        let mut bad_ver = env;
        bad_ver.fields.env_version = ENV_VERSION.wrapping_add(1);
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(ENV_VERSION.wrapping_add(1)))
        );
    }

    #[test]
    fn check_carrier_floor_unknown_carrier_fails_closed(
        suffix in "[a-z0-9-]{1,16}",
        min_tier in 0_u8..=4_u8,
        encrypted in any::<bool>(),
    ) {
        let adapter = format!("unknown-r178-{suffix}");
        prop_assert!(matches!(
            check_carrier_floor(&adapter, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(_))
        ));

        let route = ReplyRouteV1 {
            adapter,
            address: Vec::new(),
            min_security_tier: min_tier,
            correlation: None,
        };
        prop_assert!(matches!(
            check_reply_route_floor(&route),
            Err(EnvelopeError::UnknownCarrier(_))
        ));
    }
}
