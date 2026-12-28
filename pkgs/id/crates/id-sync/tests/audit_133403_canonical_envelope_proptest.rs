//! Property-based tests for `id_sync::canonical_envelope` (`CanonicalEnvelopeV1`,
//! `ReplyRouteV1`, `CapabilityChainV1`, `Admission`, `JournalBuffer`, and
//! `check_carrier_floor`).
//!
//! Producer batch: Run 153 (`id-sync-audit-133403-canonical-envelope-v1`,
//! seed `279c048c06124343`).
//! Refs #21548.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
};
use proptest::prelude::*;

fn arb_bytes32() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn arb_bytes16() -> impl Strategy<Value = [u8; 16]> {
    prop::array::uniform16(any::<u8>())
}

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        arb_bytes32().prop_map(AudienceV1::World),
        arb_bytes32().prop_map(AudienceV1::Node),
        "[a-z0-9_\-]{1,24}".prop_map(AudienceV1::GraphNamespace),
    ]
}

fn arb_payload() -> impl Strategy<Value = PayloadV1> {
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..=64).prop_map(PayloadV1::Inline),
        (arb_bytes32(), any::<u64>()).prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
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

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9\-]{1,20}",
        prop::collection::vec(any::<u8>(), 0..=48),
        0u8..=4u8,
        proptest::option::of(prop::collection::vec(any::<u8>(), 0..=32)),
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

fn sorted_unique_scope(mut items: Vec<String>) -> Vec<String> {
    items.sort();
    items.dedup();
    items
}

fn root_chain(key: &SigningKey, scope: Vec<String>, expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: key.verifying_key().to_bytes(),
        root_scope: sorted_unique_scope(scope),
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

fn build_signed_envelope(
    key: &SigningKey,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    body_kind: BodyKindV1,
    journal_link: Option<JournalLinkV1>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    payload: PayloadV1,
) -> CanonicalEnvelopeV1 {
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: key.verifying_key().to_bytes(),
        audience,
        reply_route_hash: None,
        capability_proof: root_chain(key, vec!["read".to_owned(), "write".to_owned()], 0),
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload,
    };
    fields.sign(key).unwrap()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn reply_route_canonical_roundtrip_and_trailing_byte_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let encoded = route.encode().unwrap();
        let decoded = ReplyRouteV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_)),
        ));
    }

    #[test]
    fn canonical_envelope_sign_roundtrip_verify_and_tamper_rejection(
        issuer_seed in arb_bytes32(),
        other_seed in arb_bytes32(),
        envelope_id in arb_bytes16(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        replay_nonce in 1u64..=10_000u64,
        flip_idx in 0usize..64usize,
        flip_bit in 0u8..8u8,
        bad_version in (ENV_VERSION + 1)..=u16::MAX,
        extra_byte in any::<u8>(),
    ) {
        let issuer_key = SigningKey::from_bytes(&issuer_seed);
        let env = build_signed_envelope(
            &issuer_key,
            envelope_id,
            audience,
            body_kind,
            None,
            0,
            0,
            replay_nonce,
            payload,
        );
        prop_assert_eq!(env.verify(), Ok(()));

        let encoded = env.encode().unwrap();
        let decoded = CanonicalEnvelopeV1::decode(&encoded).unwrap();
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash().unwrap(), env.content_hash().unwrap());

        // Appending any trailing byte is rejected as Malformed.
        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_)),
        ));

        // Flipping any bit in the signature fails verification.
        let mut bad_sig = env.clone();
        bad_sig.signature.0[flip_idx] ^= 1u8 << flip_bit;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        // Unsupported envelope version is rejected before signature check.
        let mut bad_ver = env.clone();
        bad_ver.fields.env_version = bad_version;
        prop_assert_eq!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version)),
        );

        // Signing with a mismatched key is refused.
        if issuer_seed != other_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            prop_assert_eq!(env.fields.sign(&other_key), Err(EnvelopeError::BadSignature));
        }
    }

    #[test]
    fn capability_chain_enforces_monotonic_scope_and_expiry_attenuation(
        root_seed in arb_bytes32(),
        delegate_seed in arb_bytes32(),
        root_abilities in prop::collection::vec("[a-z]{2,8}", 1..=6),
        parent_expiry in 100u64..=10_000u64,
        shrink_delta in 0u64..=99u64,
        widen_delta in 1u64..=1_000u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let delegate_key = SigningKey::from_bytes(&delegate_seed);
        let delegate_pub = delegate_key.verifying_key().to_bytes();

        let root_scope = sorted_unique_scope(root_abilities);
        let mut valid_chain = root_chain(&root_key, root_scope.clone(), parent_expiry);
        let child_scope = vec![root_scope[0].clone()];
        let child_expiry = parent_expiry - shrink_delta;
        valid_chain
            .delegate(&root_key, delegate_pub, child_scope.clone(), child_expiry)
            .unwrap();

        prop_assert_eq!(valid_chain.verify(), Ok(()));
        prop_assert_eq!(valid_chain.holder(), delegate_pub);
        prop_assert_eq!(valid_chain.effective_scope(), child_scope.as_slice());
        prop_assert_eq!(valid_chain.cap_ids().unwrap().len(), 2);

        // Widening scope with an ability not in parent must fail verification.
        let mut widened_scope = root_chain(&root_key, root_scope, parent_expiry);
        widened_scope
            .delegate(
                &root_key,
                delegate_pub,
                vec!["zzzz-ungranted".to_owned()],
                child_expiry,
            )
            .unwrap();
        prop_assert!(matches!(widened_scope.verify(), Err(EnvelopeError::Chain(_))));

        // Widening expiry past finite parent (or to 0 = unbounded) must fail verification.
        let mut widened_expiry = root_chain(&root_key, child_scope.clone(), parent_expiry);
        widened_expiry
            .delegate(
                &root_key,
                delegate_pub,
                child_scope.clone(),
                parent_expiry.saturating_add(widen_delta),
            )
            .unwrap();
        prop_assert!(matches!(widened_expiry.verify(), Err(EnvelopeError::Chain(_))));

        let mut unbounded_child = root_chain(&root_key, child_scope.clone(), parent_expiry);
        unbounded_child
            .delegate(&root_key, delegate_pub, child_scope, 0)
            .unwrap();
        prop_assert!(matches!(unbounded_child.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn admission_enforces_time_window_revocation_duplicates_and_nonces(
        issuer_seed in arb_bytes32(),
        id1 in arb_bytes16(),
        id2 in arb_bytes16(),
        audience in arb_audience(),
        not_before in 100u64..=5_000u64,
        window in 10u64..=5_000u64,
        nonce1 in 2u64..=10_000u64,
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);
        let expires = not_before.saturating_add(window);
        let env1 = build_signed_envelope(
            &key,
            id1,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1,
            PayloadV1::Inline(vec![1, 2, 3]),
        );

        let mut admission = Admission::new();

        // Before not_before_ms -> NotYetValid.
        prop_assert_eq!(
            admission.admit(&env1, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before)),
        );
        // After expires_at_ms -> Expired.
        prop_assert_eq!(
            admission.admit(&env1, expires.saturating_add(1), |_| false),
            Err(AdmissionError::Expired(expires)),
        );
        // Revoked capability -> Revoked.
        let root_cap = env1.fields.capability_proof.cap_ids().unwrap()[0];
        prop_assert_eq!(
            admission.admit(&env1, not_before, |cap| *cap == root_cap),
            Err(AdmissionError::Revoked(root_cap)),
        );

        // First valid admission -> Fresh; exact redelivery -> Duplicate.
        prop_assert_eq!(
            admission.admit(&env1, not_before, |_| false),
            Ok(Admitted::Fresh),
        );
        prop_assert_eq!(
            admission.admit(&env1, not_before, |_| false),
            Ok(Admitted::Duplicate),
        );

        // Different payload under the same envelope_id -> Conflict.
        let conflict_env = build_signed_envelope(
            &key,
            id1,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1.saturating_add(1),
            PayloadV1::Inline(vec![9, 9, 9]),
        );
        prop_assert_eq!(
            admission.admit(&conflict_env, not_before, |_| false),
            Err(AdmissionError::Conflict),
        );

        // Distinct envelope_id with stale nonce -> StaleNonce; nonce 0 -> UnorderedZeroNonce.
        if id2 != id1 {
            let stale_env = build_signed_envelope(
                &key,
                id2,
                audience.clone(),
                BodyKindV1::WorldAction,
                None,
                not_before,
                expires,
                nonce1 - 1,
                PayloadV1::Inline(vec![4]),
            );
            prop_assert_eq!(
                admission.admit(&stale_env, not_before, |_| false),
                Err(AdmissionError::StaleNonce {
                    nonce: nonce1 - 1,
                    last: nonce1,
                }),
            );

            let zero_nonce_env = build_signed_envelope(
                &key,
                id2,
                audience,
                BodyKindV1::WorldAction,
                None,
                not_before,
                expires,
                0,
                PayloadV1::Inline(vec![5]),
            );
            prop_assert_eq!(
                admission.admit(&zero_nonce_env, not_before, |_| false),
                Err(AdmissionError::UnorderedZeroNonce),
            );
        }
    }

    #[test]
    fn journal_buffer_orders_out_of_order_chain_and_bounds_capacity(
        issuer_seed in arb_bytes32(),
        start_id in arb_bytes32(),
        audience in arb_audience(),
        p0 in prop::collection::vec(any::<u8>(), 1..=16),
        p1 in prop::collection::vec(any::<u8>(), 1..=16),
        p2 in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&issuer_seed);

        let e0 = build_signed_envelope(
            &key,
            [0u8; 16],
            audience.clone(),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            0,
            0,
            0,
            PayloadV1::Inline(p0),
        );
        let h0 = e0.content_hash().unwrap();

        let e1 = build_signed_envelope(
            &key,
            [1u8; 16],
            audience.clone(),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h0,
                seq: 1,
            }),
            0,
            0,
            0,
            PayloadV1::Inline(p1.clone()),
        );
        let h1 = e1.content_hash().unwrap();

        let e2 = build_signed_envelope(
            &key,
            [2u8; 16],
            audience.clone(),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h1,
                seq: 2,
            }),
            0,
            0,
            0,
            PayloadV1::Inline(p2),
        );

        // Limit=1 rejects a second buffered gap entry.
        let mut small = JournalBuffer::new(1);
        prop_assert_eq!(small.push(e2.clone()).unwrap().len(), 0);
        prop_assert_eq!(small.buffered_len(), 1);
        prop_assert_eq!(
            small.push(e1.clone()),
            Err(JournalBufferError::Full { limit: 1 }),
        );

        // Out-of-order push [e2, e1] then e0 releases [e0, e1, e2] in order.
        let mut buf = JournalBuffer::new(4);
        prop_assert!(buf.push(e2.clone()).unwrap().is_empty());
        prop_assert!(buf.push(e1.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Redelivering identical waiting e1 is a no-op.
        prop_assert!(buf.push(e1.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Conflicting content at waiting seq 1 is refused.
        let mut alt_p1 = p1;
        alt_p1.push(0xFF);
        let e1_conflict = build_signed_envelope(
            &key,
            [11u8; 16],
            audience,
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h0,
                seq: 1,
            }),
            0,
            0,
            0,
            PayloadV1::Inline(alt_p1),
        );
        prop_assert_eq!(
            buf.push(e1_conflict),
            Err(JournalBufferError::JournalConflict(1)),
        );

        // Delivering genesis e0 flushes the entire contiguous chain.
        let released = buf.push(e0.clone()).unwrap();
        prop_assert_eq!(released, vec![e0, e1, e2]);
        prop_assert_eq!(buf.buffered_len(), 0);
    }

    #[test]
    fn check_carrier_floor_is_fail_closed_for_unknown_carriers(
        suffix in "[a-z0-9]{1,16}",
        min_tier in 0u8..=4u8,
        encrypted in any::<bool>(),
    ) {
        let unknown = format!("unregistered-carrier-{suffix}");
        prop_assert_eq!(
            check_carrier_floor(&unknown, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(unknown)),
        );
    }
}
