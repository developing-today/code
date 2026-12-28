//! Property-based tests for `id_sync::canonical_envelope` invariants.
//!
//! Covers canonical postcard round-trips, trailing-byte and mutation
//! rejection, reply-route commitment hashing, capability chain monotonic
//! attenuation, and unknown-carrier floor refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    AudienceV1, BodyKindV1, CanonicalEnvelopeV1, CapabilityChainV1, ENV_VERSION, EnvelopeError,
    EnvelopeFieldsV1, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn sorted_scope(raw: Vec<String>) -> Vec<String> {
    raw.into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn arb_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec("[a-z]{1,6}:[a-z]{1,6}", 0..6).prop_map(sorted_scope)
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..32),
        any::<u8>(),
        prop::option::of(prop::collection::vec(any::<u8>(), 0..16)),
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
        prop::collection::vec(any::<u8>(), 0..64).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn make_signed_envelope(
    issuer_seed: u8,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    scope: Vec<String>,
    body_kind: BodyKindV1,
    journal_link: Option<JournalLinkV1>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    payload: PayloadV1,
    reply_route_hash: Option<[u8; 32]>,
) -> CanonicalEnvelopeV1 {
    let key = signing_key(issuer_seed);
    let issuer = key.verifying_key().to_bytes();
    let chain = CapabilityChainV1 {
        root_issuer: issuer,
        root_scope: scope,
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    };
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience,
        reply_route_hash,
        capability_proof: chain,
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload,
    };
    fields.sign(&key).expect("matching issuer key must sign")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn reply_route_roundtrip_hash_determinism_and_trailing_byte_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        let err = ReplyRouteV1::decode(&with_trailing).unwrap_err();
        prop_assert!(matches!(err, EnvelopeError::Malformed(_)));
    }

    #[test]
    fn canonical_envelope_sign_encode_decode_verify_roundtrip(
        issuer_seed in any::<u8>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        scope in arb_scope(),
        body_kind in arb_body_kind(),
        has_link in any::<bool>(),
        start_id in any::<[u8; 32]>(),
        prev_hash in any::<[u8; 32]>(),
        seq in any::<u64>(),
        not_before_ms in any::<u64>(),
        expires_at_ms in any::<u64>(),
        replay_nonce in any::<u64>(),
        payload in arb_payload(),
        trailing in prop::collection::vec(any::<u8>(), 1..8),
    ) {
        let journal_link = has_link.then_some(JournalLinkV1 {
            start_id,
            prev_hash,
            seq,
        });
        let env = make_signed_envelope(
            issuer_seed,
            envelope_id,
            audience,
            scope,
            body_kind,
            journal_link,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
            None,
        );
        env.verify().unwrap();

        let bytes = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&bytes).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());
        decoded.verify().unwrap();

        let mut extra = bytes.clone();
        extra.extend_from_slice(&trailing);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&extra),
            Err(EnvelopeError::Malformed(_))
        ));

        let mut tampered = env.clone();
        tampered.signature.0[0] ^= 0x01;
        prop_assert!(matches!(tampered.verify(), Err(EnvelopeError::BadSignature)));

        let mut bad_version = env;
        bad_version.fields.env_version = ENV_VERSION.wrapping_add(1);
        prop_assert!(matches!(
            bad_version.verify(),
            Err(EnvelopeError::UnsupportedVersion(_))
        ));
    }

    #[test]
    fn signing_with_mismatched_key_fails_and_delegation_attenuates_monotonically(
        root_seed in any::<u8>(),
        delegate_seed in any::<u8>(),
        other_seed in any::<u8>(),
        root_scope in prop::collection::vec("[a-z]{1,6}:[a-z]{1,6}", 1..6).prop_map(sorted_scope),
        root_exp in 10_u64..100_000_u64,
        delta in 0_u64..10_u64,
        extra_ability in "z:[a-z]{2,6}",
    ) {
        prop_assume!(root_seed != delegate_seed);
        prop_assume!(other_seed != root_seed);

        let root_key = signing_key(root_seed);
        let delegate_key = signing_key(delegate_seed);
        let other_key = signing_key(other_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        chain.verify().unwrap();
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), root_scope.as_slice());

        // Non-holder cannot delegate.
        let wrong_holder = chain.delegate(
            &other_key,
            delegate_key.verifying_key().to_bytes(),
            root_scope.clone(),
            root_exp,
        );
        prop_assert!(matches!(wrong_holder, Err(EnvelopeError::Chain(_))));

        // Valid attenuated delegation succeeds and verifies.
        let sub_scope: Vec<String> = root_scope.iter().take(1).cloned().collect();
        let sub_exp = root_exp.saturating_sub(delta).max(1);
        chain
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                sub_scope.clone(),
                sub_exp,
            )
            .unwrap();
        chain.verify().unwrap();
        prop_assert_eq!(chain.holder(), delegate_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), sub_scope.as_slice());
        prop_assert_eq!(chain.cap_ids().unwrap().len(), 2);

        // Widening scope is rejected by verify.
        let mut widened = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        let mut wide_scope = root_scope;
        if !wide_scope.contains(&extra_ability) {
            wide_scope.push(extra_ability);
            wide_scope.sort();
            wide_scope.dedup();
            widened
                .delegate(
                    &root_key,
                    delegate_key.verifying_key().to_bytes(),
                    wide_scope,
                    sub_exp,
                )
                .unwrap();
            prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));
        }

        // Extending expiry beyond parent is rejected by verify.
        let mut outliving = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: sub_scope.clone(),
            root_expires_at_ms: root_exp,
            links: Vec::new(),
        };
        outliving
            .delegate(
                &root_key,
                delegate_key.verifying_key().to_bytes(),
                sub_scope,
                root_exp.saturating_add(1),
            )
            .unwrap();
        prop_assert!(matches!(outliving.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn unknown_carrier_is_always_refused_fail_closed(
        suffix in "[a-z0-9]{1,12}",
        min_tier in any::<u8>(),
        encrypted in any::<bool>(),
    ) {
        let carrier = format!("unknown-carrier-{suffix}");
        let err = check_carrier_floor(&carrier, min_tier, encrypted).unwrap_err();
        prop_assert_eq!(err, EnvelopeError::UnknownCarrier(carrier.clone()));

        let route = ReplyRouteV1 {
            adapter: carrier.clone(),
            address: vec![1, 2, 3],
            min_security_tier: min_tier,
            correlation: None,
        };
        let route_err = check_reply_route_floor(&route).unwrap_err();
        prop_assert_eq!(route_err, EnvelopeError::UnknownCarrier(carrier));
    }
}
