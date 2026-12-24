//! Property-based tests for `id_sync::canonical_envelope`.
//!
//! Covers `ReplyRouteV1` codec/hash round-trips, `CapabilityChainV1` delegation
//! and holder verification, `CanonicalEnvelopeV1` sign/encode/decode/verify
//! round-trips, signature and version tampering rejection, and carrier floor checks.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1,
    PayloadV1, ReplyRouteV1, check_reply_route_floor,
};
use proptest::prelude::*;

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn make_fields(
    issuer: [u8; 32],
    envelope_id: [u8; 16],
    world_id: [u8; 32],
    nonce: u64,
    payload: Vec<u8>,
    reply_route_hash: Option<[u8; 32]>,
    capability_proof: CapabilityChainV1,
) -> EnvelopeFieldsV1 {
    EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience: AudienceV1::World(world_id),
        reply_route_hash,
        capability_proof,
        body_kind: BodyKindV1::WorldAction,
        journal_link: None,
        not_before_ms: 1_000,
        expires_at_ms: 10_000,
        replay_nonce: nonce,
        payload: PayloadV1::Inline(payload),
    }
}

proptest! {
    #[test]
    fn prop_reply_route_encode_decode_roundtrip_and_hash_determinism(
        adapter in "[a-z0-9._-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..64),
        min_security_tier in 0u8..=3,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());
    }

    #[test]
    fn prop_unknown_reply_route_adapter_rejected_by_carrier_floor(
        suffix in "[a-z0-9]{4,12}",
        tier in 0u8..=3,
    ) {
        let adapter = format!("unknown-adapter-{suffix}");
        let route = ReplyRouteV1 {
            adapter: adapter.clone(),
            address: vec![1, 2, 3],
            min_security_tier: tier,
            correlation: None,
        };
        prop_assert_eq!(
            check_reply_route_floor(&route),
            Err(EnvelopeError::UnknownCarrier(adapter))
        );
    }

    #[test]
    fn prop_capability_chain_delegation_verifies_and_rejects_non_holder(
        root_seed in 1u8..=80,
        delegate_seed in 81u8..=160,
        intruder_seed in 161u8..=240,
        root_exp in 5_000u64..20_000,
        del_exp_offset in 0u64..4_000,
    ) {
        let root_sk = key(root_seed);
        let root_pk = root_sk.verifying_key().to_bytes();
        let del_pk = key(delegate_seed).verifying_key().to_bytes();
        let intruder_sk = key(intruder_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pk,
            root_scope: vec!["world:read".to_owned(), "world:write".to_owned()],
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_pk);
        prop_assert_eq!(chain.verify(), Ok(()));

        // Non-holder cannot delegate.
        prop_assert!(matches!(
            chain.delegate(&intruder_sk, del_pk, vec!["world:read".to_owned()], root_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Legitimate narrowing delegation verifies and transfers holder.
        let del_exp = root_exp - del_exp_offset;
        prop_assert_eq!(
            chain.delegate(&root_sk, del_pk, vec!["world:read".to_owned()], del_exp),
            Ok(())
        );
        prop_assert_eq!(chain.holder(), del_pk);
        prop_assert_eq!(chain.effective_scope(), &["world:read".to_owned()]);
        prop_assert_eq!(chain.verify(), Ok(()));
        prop_assert_eq!(chain.cap_ids().unwrap().len(), 2);
    }

    #[test]
    fn prop_canonical_envelope_sign_encode_decode_verify_and_tamper_rejection(
        issuer_seed in 1u8..=250,
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in any::<u64>(),
        payload in prop::collection::vec(any::<u8>(), 0..96),
        flip in 1u8..=255,
    ) {
        let sk = key(issuer_seed);
        let pk = sk.verifying_key().to_bytes();
        let chain = CapabilityChainV1 {
            root_issuer: pk,
            root_scope: vec!["world:write".to_owned()],
            root_expires_at_ms: 20_000,
            links: Vec::new(),
        };
        let fields = make_fields(pk, envelope_id, world_id, nonce, payload, None, chain);
        let env = fields.sign(&sk).unwrap();

        let encoded = env.encode().unwrap();
        let decoded = id_sync::canonical_envelope::CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.verify(), Ok(()));
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Flipping a signature byte fails BadSignature.
        let mut bad_sig = decoded.clone();
        bad_sig.signature.0[0] ^= flip;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version fails UnsupportedVersion.
        let mut bad_ver = decoded;
        bad_ver.fields.env_version = ENV_VERSION + 1;
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(ENV_VERSION + 1))
        );
    }
}
