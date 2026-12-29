//! Property-based tests for `id_sync::canonical_envelope` (#4406, #21548).
//!
//! Covers `ReplyRouteV1` canonical encode/decode/hash round-trips, fail-closed
//! `check_carrier_floor` and `check_reply_route_floor` policy enforcement,
//! `CanonicalEnvelopeV1` Ed25519 sign/encode/decode/verify round-trips, and
//! `CapabilityChainV1` monotonic delegation attenuation and widening refusal.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, PayloadV1, ReplyRouteV1, check_carrier_floor, check_reply_route_floor,
};
use proptest::prelude::*;

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        prop_oneof![
            Just("quic".to_owned()),
            Just("tor".to_owned()),
            Just("wss".to_owned()),
            Just("mqtt".to_owned()),
            Just("rest".to_owned()),
            Just("https-sse".to_owned()),
            Just("email".to_owned()),
            Just("idbundle".to_owned()),
        ],
        prop::collection::vec(any::<u8>(), 0..=32),
        0u8..=4u8,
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

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{2,8}\\.[a-z]{2,8}", 1..=5)
        .prop_map(|set| set.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_v1_encode_decode_hash_round_trip_and_trailing_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let Ok(bytes) = route.encode() else {
            prop_assert!(false, "ReplyRouteV1::encode must succeed");
            return Ok(());
        };
        let Ok(decoded) = ReplyRouteV1::decode(&bytes) else {
            prop_assert!(false, "ReplyRouteV1::decode must round-trip canonical bytes");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(decoded.hash(), route.hash());

        let mut with_trailing = bytes;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn carrier_and_reply_route_floors_enforce_tiers_and_fail_closed(
        floor in 0u8..=4u8,
        encrypted in any::<bool>(),
        unknown in "[a-z]{11,18}",
    ) {
        let known = [
            ("quic", 3u8),
            ("tor", 3u8),
            ("wss", 2u8),
            ("mqtt", 2u8),
            ("rest", 2u8),
            ("https-sse", 2u8),
            ("email", 1u8),
            ("idbundle", 1u8),
        ];
        for (name, tier) in known {
            let effective = if encrypted { tier.max(3) } else { tier };
            let res = check_carrier_floor(name, floor, encrypted);
            if effective >= floor {
                prop_assert_eq!(res, Ok(effective));
            } else {
                prop_assert_eq!(
                    res,
                    Err(EnvelopeError::CarrierDowngrade {
                        carrier: name.to_owned(),
                        tier,
                        required: floor,
                    })
                );
            }

            let route = ReplyRouteV1 {
                adapter: name.to_owned(),
                address: Vec::new(),
                min_security_tier: floor,
                correlation: None,
            };
            let route_res = check_reply_route_floor(&route);
            if tier >= floor {
                prop_assert_eq!(route_res, Ok(()));
            } else {
                prop_assert!(matches!(route_res, Err(EnvelopeError::CarrierDowngrade { .. })), "expected EnvelopeError::CarrierDowngrade");
            }
        }

        prop_assert_eq!(
            check_carrier_floor(&unknown, floor, encrypted),
            Err(EnvelopeError::UnknownCarrier(unknown))
        );
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_round_trip(
        issuer_seed in any::<[u8; 32]>(),
        wrong_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        world_id in any::<[u8; 32]>(),
        scope in arb_sorted_scope(),
        payload in prop::collection::vec(any::<u8>(), 0..=64),
        replay_nonce in any::<u64>(),
        bad_version in any::<u16>().prop_filter("non-v1 env_version", |&v| v != ENV_VERSION),
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let issuer = key.verifying_key().to_bytes();
        let chain = CapabilityChainV1 {
            root_issuer: issuer,
            root_scope: scope,
            root_expires_at_ms: 0,
            links: Vec::new(),
        };
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience: AudienceV1::World(world_id),
            reply_route_hash: None,
            capability_proof: chain,
            body_kind: BodyKindV1::WorldAction,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload: PayloadV1::Inline(payload),
        };

        let wrong_key = SigningKey::from_bytes(&wrong_seed);
        if wrong_key.verifying_key().to_bytes() != issuer {
            prop_assert_eq!(fields.clone().sign(&wrong_key), Err(EnvelopeError::BadSignature));
        }

        let Ok(env) = fields.sign(&key) else {
            prop_assert!(false, "EnvelopeFieldsV1::sign with matching key must succeed");
            return Ok(());
        };
        prop_assert_eq!(env.verify(), Ok(()));

        let Ok(bytes) = env.encode() else {
            prop_assert!(false, "CanonicalEnvelopeV1::encode must succeed");
            return Ok(());
        };
        let Ok(decoded) = CanonicalEnvelopeV1::decode(&bytes) else {
            prop_assert!(false, "CanonicalEnvelopeV1::decode must round-trip");
            return Ok(());
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash(), env.content_hash());
        prop_assert_eq!(decoded.verify(), Ok(()));

        // Flipping a signature bit must fail verification.
        let mut tampered_sig = env.clone();
        tampered_sig.signature.0[0] ^= 0x01;
        prop_assert_eq!(tampered_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version fails with UnsupportedVersion before signature check.
        let mut bad_ver_env = env;
        bad_ver_env.fields.env_version = bad_version;
        prop_assert_eq!(
            bad_ver_env.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );
    }

    #[test]
    fn capability_chain_enforces_monotonic_delegation_and_rejects_widening(
        root_seed in any::<[u8; 32]>(),
        child_seed in any::<[u8; 32]>(),
        root_scope in arb_sorted_scope(),
        root_expiry in 100u64..=10_000_000u64,
        shrink_by in 0u64..=99u64,
        extend_by in 1u64..=10_000u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let child_key = SigningKey::from_bytes(&child_seed);
        let root_pk = root_key.verifying_key().to_bytes();
        let child_pk = child_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pk,
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_pk);
        prop_assert_eq!(chain.effective_scope(), root_scope.as_slice());

        // Narrowing scope (first element) and non-increasing expiry must verify.
        let narrowed_scope = vec![root_scope[0].clone()];
        let child_expiry = root_expiry.saturating_sub(shrink_by).max(1);
        let Ok(()) = chain.delegate(&root_key, child_pk, narrowed_scope.clone(), child_expiry)
        else {
            prop_assert!(false, "holder delegation must succeed");
            return Ok(());
        };
        prop_assert_eq!(chain.holder(), child_pk);
        prop_assert_eq!(chain.effective_scope(), narrowed_scope.as_slice());
        prop_assert_eq!(chain.verify(), Ok(()));
        if let Ok(ids) = chain.cap_ids() {
            prop_assert_eq!(ids.len(), 2);
        }

        // Expiry outliving parent must fail verify().
        let mut outliving = CapabilityChainV1 {
            root_issuer: root_pk,
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let _ = outliving.delegate(
            &root_key,
            child_pk,
            narrowed_scope,
            root_expiry.saturating_add(extend_by),
        );
        prop_assert!(matches!(outliving.verify(), Err(EnvelopeError::Chain(_))));

        // Scope widening beyond root must fail verify().
        let mut widened = CapabilityChainV1 {
            root_issuer: root_pk,
            root_scope,
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        let _ = widened.delegate(
            &root_key,
            child_pk,
            vec!["zzz.ungranted".to_owned()],
            child_expiry,
        );
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));
    }
}
