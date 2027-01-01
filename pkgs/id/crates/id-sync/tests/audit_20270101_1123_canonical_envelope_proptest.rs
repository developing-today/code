//! Property-based tests for `id_sync::canonical_envelope` (`Sig64`,
//! `ReplyRouteV1`, `CapabilityChainV1`, and `CanonicalEnvelopeV1`).

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, Sig64,
};
use proptest::prelude::*;

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9-]{1,24}",
        prop::collection::vec(any::<u8>(), 0..=48),
        any::<u8>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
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
        "[a-z0-9_.-]{1,32}".prop_map(AudienceV1::GraphNamespace),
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
        prop::collection::vec(any::<u8>(), 0..=64).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn make_root_chain(root_key: &SigningKey, expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: root_key.verifying_key().to_bytes(),
        root_scope: vec!["read".to_owned(), "write".to_owned()],
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn sig64_postcard_roundtrip_and_fixed_size(bytes in prop::collection::vec(any::<u8>(), 64)) {
        let mut arr = [0u8; 64];
        arr.copy_from_slice(&bytes);
        let sig = Sig64(arr);
        let encoded = postcard::to_allocvec(&sig)
            .map_err(|err| TestCaseError::fail(format!("encode sig64 failed: {err}")))?;
        prop_assert_eq!(encoded.len(), 64);
        prop_assert_eq!(&encoded[..], &arr[..]);
        let decoded: Sig64 = postcard::from_bytes(&encoded)
            .map_err(|err| TestCaseError::fail(format!("decode sig64 failed: {err}")))?;
        prop_assert_eq!(decoded, sig);
        let dbg_str = format!("{sig:?}");
        prop_assert!(dbg_str.starts_with("Sig64(") && dbg_str.ends_with(")"));
    }

    #[test]
    fn reply_route_roundtrip_trailing_rejection_and_hash(
        route in arb_reply_route(),
        extra in any::<u8>(),
    ) {
        let encoded = route
            .encode()
            .map_err(|err| TestCaseError::fail(format!("route encode failed: {err}")))?;
        let decoded = ReplyRouteV1::decode(&encoded)
            .map_err(|err| TestCaseError::fail(format!("route decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &route);

        let hash_a = route
            .hash()
            .map_err(|err| TestCaseError::fail(format!("route hash a failed: {err}")))?;
        let hash_b = decoded
            .hash()
            .map_err(|err| TestCaseError::fail(format!("route hash b failed: {err}")))?;
        prop_assert_eq!(hash_a, hash_b);

        let mut trailing = encoded;
        trailing.push(extra);
        prop_assert!(ReplyRouteV1::decode(&trailing).is_err());
    }

    #[test]
    fn capability_chain_delegation_verifies_and_enforces_attenuation(
        root_seed in any::<[u8; 32]>(),
        del_seed in any::<[u8; 32]>(),
        root_exp in 1_000u64..100_000u64,
        del_offset in 0u64..1_000u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let del_key = SigningKey::from_bytes(&del_seed);
        let del_pub = del_key.verifying_key().to_bytes();

        let mut chain = make_root_chain(&root_key, root_exp);
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), &["read".to_owned(), "write".to_owned()]);

        let tighter_exp = root_exp.saturating_sub(del_offset).max(1);
        chain
            .delegate(&root_key, del_pub, vec!["read".to_owned()], tighter_exp)
            .map_err(|err| TestCaseError::fail(format!("delegate failed: {err}")))?;
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), del_pub);
        prop_assert_eq!(chain.effective_scope(), &["read".to_owned()]);

        // Escalating scope past holder's grant must fail verification.
        let mut escalated_scope = make_root_chain(&root_key, root_exp);
        escalated_scope
            .delegate(
                &root_key,
                del_pub,
                vec!["admin".to_owned()],
                tighter_exp,
            )
            .map_err(|err| TestCaseError::fail(format!("delegate scope failed: {err}")))?;
        prop_assert!(matches!(escalated_scope.verify(), Err(EnvelopeError::Chain(_))));

        // Extending expiry past root's expiry must fail verification.
        let mut extended_expiry = make_root_chain(&root_key, root_exp);
        extended_expiry
            .delegate(
                &root_key,
                del_pub,
                vec!["read".to_owned()],
                root_exp.saturating_add(1),
            )
            .map_err(|err| TestCaseError::fail(format!("delegate expiry failed: {err}")))?;
        prop_assert!(matches!(extended_expiry.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_and_tamper(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        not_before_ms in 0u64..10_000u64,
        ttl_ms in 1u64..10_000u64,
        replay_nonce in any::<u64>(),
        extra_byte in any::<u8>(),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let issuer = key.verifying_key().to_bytes();
        let expires_at_ms = not_before_ms.saturating_add(ttl_ms);
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash: None,
            capability_proof: make_root_chain(&key, expires_at_ms),
            body_kind,
            journal_link: None,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
        };

        let env = fields
            .sign(&key)
            .map_err(|err| TestCaseError::fail(format!("sign failed: {err}")))?;
        prop_assert!(env.verify().is_ok());

        let bytes = env
            .encode()
            .map_err(|err| TestCaseError::fail(format!("encode failed: {err}")))?;
        let decoded = CanonicalEnvelopeV1::decode(&bytes)
            .map_err(|err| TestCaseError::fail(format!("decode failed: {err}")))?;
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let h1 = env
            .content_hash()
            .map_err(|err| TestCaseError::fail(format!("hash 1 failed: {err}")))?;
        let h2 = decoded
            .content_hash()
            .map_err(|err| TestCaseError::fail(format!("hash 2 failed: {err}")))?;
        prop_assert_eq!(h1, h2);

        // Trailing byte must be refused.
        let mut with_trailing = bytes;
        with_trailing.push(extra_byte);
        prop_assert!(CanonicalEnvelopeV1::decode(&with_trailing).is_err());

        // Flipping any signature byte must fail verification.
        let mut tampered = env;
        tampered.signature.0[0] ^= 0x01;
        prop_assert!(tampered.verify().is_err());
    }
}
