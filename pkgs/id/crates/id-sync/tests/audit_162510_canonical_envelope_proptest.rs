//! Property-based audit tests for `id_sync::canonical_envelope` (ID-ENV/1).
//!
//! Produced by Run 204 (`Gemini 22:47:44 id-sync audit`, seed `4a9114c60457a244`).
//! Refs #21548, Refs #5808, Refs #4406, Refs #25105.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use proptest::prelude::*;

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    any::<u8>().prop_map(|b| [b; 32])
}

fn audience_strategy() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        bytes32_strategy().prop_map(AudienceV1::World),
        bytes32_strategy().prop_map(AudienceV1::Node),
        "[a-z0-9./-]{1,20}".prop_map(AudienceV1::GraphNamespace),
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

fn payload_strategy() -> impl Strategy<Value = PayloadV1> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..48).prop_map(PayloadV1::Inline),
        (bytes32_strategy(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn reply_route_strategy() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..32),
        0u8..=4u8,
        prop::option::of(prop::collection::vec(any::<u8>(), 0..24)),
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

fn sorted_scope_strategy() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{2,8}", 1..5).prop_map(|s| s.into_iter().collect())
}

proptest! {
    #[test]
    fn prop_reply_route_encode_decode_hash_and_trailing_bytes(
        route in reply_route_strategy(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        if !encoded.is_empty() {
            prop_assert!(matches!(
                ReplyRouteV1::decode(&encoded[..encoded.len() - 1]),
                Err(EnvelopeError::Malformed(_))
            ));
        }
    }

    #[test]
    fn prop_capability_chain_attenuation_and_widening_rejected(
        root_seed in 1u8..120u8,
        del_seed in 121u8..250u8,
        root_scope in sorted_scope_strategy(),
        root_exp in 100u64..10_000u64,
        child_exp_offset in 0u64..50u64,
    ) {
        let root_key = SigningKey::from_bytes(&[root_seed; 32]);
        let del_key = SigningKey::from_bytes(&[del_seed; 32]);
        let root_pub = root_key.verifying_key().to_bytes();
        let del_pub = del_key.verifying_key().to_bytes();

        let mut chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(chain.holder(), root_pub);
        prop_assert_eq!(chain.effective_scope(), root_scope.as_slice());
        prop_assert_eq!(chain.verify(), Ok(()));

        // Non-holder cannot delegate.
        prop_assert!(matches!(
            chain.delegate(&del_key, del_pub, root_scope.clone(), root_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Valid attenuated delegation succeeds.
        let child_scope = vec![root_scope[0].clone()];
        let child_exp = root_exp.saturating_sub(child_exp_offset).max(1);
        chain.delegate(&root_key, del_pub, child_scope.clone(), child_exp).unwrap();
        prop_assert_eq!(chain.holder(), del_pub);
        prop_assert_eq!(chain.effective_scope(), child_scope.as_slice());
        prop_assert_eq!(chain.verify(), Ok(()));

        let cap_ids = chain.cap_ids().unwrap();
        prop_assert_eq!(cap_ids.len(), 2);
        prop_assert_eq!(cap_ids[0], chain.root_cap_id().unwrap());

        // Widening scope past parent fails verification.
        let mut widened_scope_chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        let mut widened_scope = root_scope;
        widened_scope.push("zzzz_extra_ability".to_owned());
        widened_scope.sort();
        widened_scope.dedup();
        widened_scope_chain
            .delegate(&root_key, del_pub, widened_scope, child_exp)
            .unwrap();
        prop_assert!(matches!(
            widened_scope_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));

        // Extending expiry past bounded parent fails verification.
        let mut widened_exp_chain = CapabilityChainV1 {
            root_issuer: root_pub,
            root_scope: child_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        widened_exp_chain
            .delegate(&root_key, del_pub, child_scope, root_exp.saturating_add(1))
            .unwrap();
        prop_assert!(matches!(
            widened_exp_chain.verify(),
            Err(EnvelopeError::Chain(_))
        ));
    }

    #[test]
    fn prop_canonical_envelope_sign_encode_decode_verify_and_tamper(
        key_seed in 1u8..255u8,
        env_id_byte in any::<u8>(),
        audience in audience_strategy(),
        body_kind in body_kind_strategy(),
        payload in payload_strategy(),
        has_journal in any::<bool>(),
        seq in 0u64..1000u64,
        not_before_ms in 0u64..1000u64,
        expires_at_ms in 0u64..1000u64,
        replay_nonce in 0u64..1000u64,
        bad_version in 2u16..100u16,
    ) {
        let key = SigningKey::from_bytes(&[key_seed; 32]);
        let issuer = key.verifying_key().to_bytes();
        let journal_link = if has_journal {
            Some(JournalLinkV1 {
                start_id: [1u8; 32],
                prev_hash: [0u8; 32],
                seq,
            })
        } else {
            None
        };
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id: [env_id_byte; 16],
            issuer,
            audience,
            reply_route_hash: None,
            capability_proof: CapabilityChainV1 {
                root_issuer: issuer,
                root_scope: vec!["write".to_owned()],
                root_expires_at_ms: 0,
                links: Vec::new(),
            },
            body_kind,
            journal_link,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
        };

        let signed = fields.clone().sign(&key).unwrap();
        prop_assert_eq!(signed.verify(), Ok(()));

        let encoded = signed.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &signed);
        prop_assert_eq!(signed.content_hash().unwrap(), decoded.content_hash().unwrap());

        // Trailing bytes rejected by canonical decoder.
        let mut with_extra = encoded;
        with_extra.push(0x00);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&with_extra),
            Err(EnvelopeError::Malformed(_))
        ));

        // Flipping a signature byte fails verification.
        let mut bad_sig = signed;
        bad_sig.signature.0[0] ^= 0x80;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported version is rejected on verify.
        let mut bad_ver_fields = fields;
        bad_ver_fields.env_version = bad_version;
        let bad_ver_env = bad_ver_fields.sign(&key).unwrap();
        prop_assert_eq!(
            bad_ver_env.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );
    }

    #[test]
    fn prop_unknown_carrier_fails_closed_for_floor_checks(
        suffix in "[a-z0-9]{4,12}",
        min_tier in 0u8..=4u8,
        encrypted in any::<bool>(),
    ) {
        let adapter = format!("unknown-carrier-{suffix}");
        prop_assert_eq!(
            check_carrier_floor(&adapter, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(adapter.clone()))
        );
        let route = ReplyRouteV1 {
            adapter: adapter.clone(),
            address: vec![1, 2, 3],
            min_security_tier: min_tier,
            correlation: None,
        };
        prop_assert_eq!(
            check_reply_route_floor(&route),
            Err(EnvelopeError::UnknownCarrier(adapter))
        );
    }
}
