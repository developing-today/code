//! Property-based tests for `id_sync::canonical_envelope` (Crate Audit 1A, Run 2317).
//!
//! Covers `ReplyRouteV1` canonical postcard encode/decode round-trips, BLAKE3
//! hashing, and trailing-byte rejection; `CapabilityChainV1` delegation
//! attenuation, holder tracking, widening rejection, and wrong-signer rejection;
//! and `CanonicalEnvelopeV1` sign/encode/decode/verify round-trips, version
//! checks, and tamper detection.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1,
};
use proptest::prelude::*;

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9_-]{1,20}",
        prop::collection::vec(any::<u8>(), 0..64),
        any::<u8>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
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

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,24}".prop_map(AudienceV1::GraphNamespace),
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
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

proptest! {
    #[test]
    fn reply_route_roundtrips_canonically_and_rejects_trailing_bytes(
        route in arb_reply_route(),
        extra_byte in any::<u8>(),
    ) {
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode failed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode failed"));
        };
        prop_assert_eq!(decoded, route.clone());

        let Ok(h1) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash 1 failed"));
        };
        let Ok(h2) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash 2 failed"));
        };
        prop_assert_eq!(h1, h2);

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn capability_chain_attenuation_verifies_and_widening_or_wrong_signer_fails(
        root_seed in any::<[u8; 32]>(),
        delegate_seed in any::<[u8; 32]>(),
        impostor_seed in any::<[u8; 32]>(),
        root_exp in 10_000u64..1_000_000,
        attenuated_delta in 0u64..5_000,
    ) {
        prop_assume!(root_seed != impostor_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let impostor_key = SigningKey::from_bytes(&impostor_seed);
        let delegate_pub = delegate_key.verifying_key().to_bytes();

        let base_chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["read".to_owned(), "write".to_owned()],
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(base_chain.verify(), Ok(()));
        prop_assert_eq!(base_chain.holder(), root_key.verifying_key().to_bytes());

        // Valid attenuated delegation: subset scope & earlier/equal expiry.
        let mut attenuated = base_chain.clone();
        let child_exp = root_exp.saturating_sub(attenuated_delta).max(1);
        let res = attenuated.delegate(&root_key, delegate_pub, vec!["read".to_owned()], child_exp);
        prop_assert_eq!(res, Ok(()));
        prop_assert_eq!(attenuated.verify(), Ok(()));
        prop_assert_eq!(attenuated.holder(), delegate_pub);
        prop_assert_eq!(attenuated.effective_scope(), &["read".to_owned()]);

        // Non-holder signer must be rejected by delegate().
        let mut wrong_signer = base_chain.clone();
        prop_assert!(matches!(
            wrong_signer.delegate(&impostor_key, delegate_pub, vec!["read".to_owned()], child_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Scope widening ("admin" not in root_scope) must fail verify().
        let mut widened = base_chain;
        let res = widened.delegate(
            &root_key,
            delegate_pub,
            vec!["admin".to_owned(), "read".to_owned()],
            child_exp,
        );
        prop_assert_eq!(res, Ok(()));
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn canonical_envelope_roundtrips_and_rejects_bad_version_and_tampered_signature(
        issuer_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        not_before_ms in 0u64..100_000,
        expires_at_ms in 0u64..100_000,
        replay_nonce in 1u64..10_000,
        payload in arb_payload(),
        bad_version in 2u16..100,
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let chain = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: vec!["world.act".to_owned()],
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash: None,
            capability_proof: chain,
            body_kind,
            journal_link: None,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
        };

        let Ok(env) = fields.sign(&key) else {
            return Err(TestCaseError::fail("EnvelopeFieldsV1::sign failed"));
        };
        prop_assert_eq!(env.verify(), Ok(()));

        let Ok(bytes) = env.encode() else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::encode failed"));
        };
        let Ok(decoded) = id_sync::canonical_envelope::CanonicalEnvelopeV1::decode(&bytes) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::decode failed"));
        };
        prop_assert_eq!(decoded.clone(), env.clone());
        prop_assert_eq!(decoded.content_hash(), env.content_hash());

        // Flipping a signature byte must fail verify() with BadSignature.
        let mut bad_sig = env.clone();
        bad_sig.signature.0[0] ^= 0xFF;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version must fail verify() with UnsupportedVersion.
        let mut bad_ver = env;
        bad_ver.fields.env_version = bad_version;
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );
    }
}
