//! Property-based tests for `canonical_envelope` (`ReplyRouteV1`,
//! `CapabilityChainV1`, `CanonicalEnvelopeV1`, and carrier floor checks)
//! (`id-sync` audit batch 20261223-010446, Rank 3).

#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, check_reply_route_floor,
};
use proptest::prelude::*;

fn signing_key(seed: [u8; 32]) -> SigningKey {
    SigningKey::from_bytes(&seed)
}

proptest! {
    #[test]
    fn reply_route_canonical_roundtrip_trailing_rejection_and_floor_enforcement(
        address in proptest::collection::vec(any::<u8>(), 0..64),
        correlation in proptest::option::of(proptest::collection::vec(any::<u8>(), 0..32)),
        extra in proptest::collection::vec(any::<u8>(), 1..16),
        required_tier in 0u8..=4u8,
        encrypted in any::<bool>(),
    ) {
        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address,
            min_security_tier: required_tier,
            correlation,
        };
        let bytes = route.encode().expect("reply route encodes");
        let decoded = ReplyRouteV1::decode(&bytes).expect("reply route decodes");
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().expect("hash 1"), decoded.hash().expect("hash 2"));

        let mut trailing = bytes;
        trailing.extend_from_slice(&extra);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        // https-sse has registry tier 2.
        if required_tier <= 2 {
            prop_assert!(check_reply_route_floor(&route).is_ok());
        } else {
            prop_assert_eq!(
                check_reply_route_floor(&route),
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: "https-sse".to_owned(),
                    tier: 2,
                    required: required_tier,
                })
            );
        }

        // Encrypted payload lifts effective confidentiality tier to 3 on registered carriers.
        let floor_res = check_carrier_floor("email", required_tier, encrypted);
        let expected_effective = if encrypted { 3u8 } else { 1u8 };
        if expected_effective >= required_tier {
            prop_assert_eq!(floor_res, Ok(expected_effective));
        } else {
            prop_assert_eq!(
                floor_res,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: "email".to_owned(),
                    tier: 1,
                    required: required_tier,
                })
            );
        }

        // Unknown carrier always fails closed.
        prop_assert_eq!(
            check_carrier_floor("unregistered-carrier", 0, encrypted),
            Err(EnvelopeError::UnknownCarrier("unregistered-carrier".to_owned()))
        );
    }

    #[test]
    fn capability_chain_delegation_attenuates_and_rejects_widening_or_wrong_holder(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        root_exp in 1_000u64..100_000,
        shrink in 0u64..500,
    ) {
        prop_assume!(root_seed != mid_seed && mid_seed != leaf_seed && root_seed != leaf_seed);
        let root_key = signing_key(root_seed);
        let mid_key = signing_key(mid_seed);
        let leaf_key = signing_key(leaf_seed);
        let root_vk = root_key.verifying_key().to_bytes();
        let mid_vk = mid_key.verifying_key().to_bytes();
        let leaf_vk = leaf_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_vk,
            root_scope: vec!["read".to_owned(), "write".to_owned()],
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_vk);
        prop_assert!(chain.verify().is_ok());

        // Non-holder cannot delegate.
        prop_assert!(matches!(
            chain.delegate(&mid_key, leaf_vk, vec!["read".to_owned()], root_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Valid attenuated delegation succeeds.
        let mid_exp = root_exp - shrink;
        chain
            .delegate(&root_key, mid_vk, vec!["read".to_owned()], mid_exp)
            .expect("holder delegates");
        prop_assert_eq!(chain.holder(), mid_vk);
        prop_assert_eq!(chain.effective_scope(), &["read".to_owned()]);
        prop_assert!(chain.verify().is_ok());

        // Widening scope in next link fails verify().
        let mut widened = chain.clone();
        widened
            .delegate(&mid_key, leaf_vk, vec!["read".to_owned(), "write".to_owned()], mid_exp)
            .expect("delegate signs link");
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn canonical_envelope_sign_verify_roundtrip_and_version_check(
        issuer_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        env_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        nonce in any::<u64>(),
        payload in proptest::collection::vec(any::<u8>(), 0..128),
        bad_version in (0u16..=u16::MAX).prop_filter("non-v1 env version", |v| *v != ENV_VERSION),
    ) {
        prop_assume!(issuer_seed != other_seed);
        let issuer_key = signing_key(issuer_seed);
        let other_key = signing_key(other_seed);
        let issuer_vk = issuer_key.verifying_key().to_bytes();

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: env_id,
            issuer: issuer_vk,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer_vk,
                root_scope: vec!["world.act".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce: nonce,
            payload: PayloadV1::Inline(payload),
        };

        // Signing with a mismatched key fails closed.
        prop_assert_eq!(fields.clone().sign(&other_key), Err(EnvelopeError::BadSignature));

        let signed = fields.sign(&issuer_key).expect("issuer signs envelope");
        prop_assert!(signed.verify().is_ok());

        let bytes = signed.encode().expect("envelope encodes");
        let decoded = CanonicalEnvelopeV1::decode(&bytes).expect("envelope decodes");
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(signed.content_hash().expect("h1"), decoded.content_hash().expect("h2"));

        // Unsupported version fails verify with UnsupportedVersion.
        let mut wrong_ver = signed;
        wrong_ver.fields.env_version = bad_version;
        prop_assert_eq!(
            wrong_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );
    }
}
