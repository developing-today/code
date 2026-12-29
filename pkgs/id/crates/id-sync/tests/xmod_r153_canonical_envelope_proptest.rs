//! Property-based tests for `id_sync::canonical_envelope` (Run 153, Refs #21548).
//!
//! Covers canonical postcard encoding/decoding, `ReplyRouteV1` hashing and
//! trailing-byte rejection, `CapabilityChainV1` monotonic attenuation and
//! tampering refusal, `CanonicalEnvelopeV1` signing/verification, `Admission`
//! receipt-time validity/revocation/dedup/replay-nonce rules, `JournalBuffer`
//! out-of-order prefix release, and fail-closed carrier floor checks.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use proptest::prelude::*;

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        proptest::collection::vec(b'a'..=b'z', 1..=16)
            .prop_map(|b| AudienceV1::GraphNamespace(String::from_utf8(b).unwrap_or_default())),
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
        proptest::collection::vec(any::<u8>(), 0..=64).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>())
            .prop_map(|(blake3, len)| PayloadV1::BlobRef { blake3, len }),
    ]
}

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    proptest::collection::btree_set(
        proptest::collection::vec(b'a'..=b'z', 1..=8)
            .prop_map(|b| format!("cap.{}", String::from_utf8(b).unwrap_or_default())),
        1..=5,
    )
    .prop_map(|set| set.into_iter().collect())
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        proptest::collection::vec(b'a'..=b'z', 1..=12)
            .prop_map(|b| String::from_utf8(b).unwrap_or_default()),
        proptest::collection::vec(any::<u8>(), 0..=32),
        0_u8..=3,
        prop::option::of(proptest::collection::vec(any::<u8>(), 0..=16)),
    )
        .prop_map(|(adapter, address, min_security_tier, correlation)| {
            ReplyRouteV1 {
                adapter,
                address,
                min_security_tier,
                correlation,
            }
        })
}

fn make_root_chain(key: &SigningKey, scope: Vec<String>, expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: key.verifying_key().to_bytes(),
        root_scope: scope,
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

proptest! {
    #[test]
    fn prop_reply_route_encode_decode_and_trailing_bytes(
        route in arb_reply_route(),
        trailing in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode must succeed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode must round-trip"));
        };
        prop_assert_eq!(&decoded, &route);

        let Ok(hash_a) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash must succeed"));
        };
        let Ok(hash_b) = decoded.hash() else {
            return Err(TestCaseError::fail("decoded ReplyRouteV1::hash must succeed"));
        };
        prop_assert_eq!(hash_a, hash_b);

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));
    }

    #[test]
    fn prop_capability_chain_delegation_attenuation_and_refusals(
        root_secret in any::<[u8; 32]>(),
        child_secret in any::<[u8; 32]>(),
        foreign_secret in any::<[u8; 32]>(),
        scope in arb_sorted_scope(),
        root_exp in 1_000_u64..=10_000_000,
        shrink in 0_u64..=999,
    ) {
        let root_key = SigningKey::from_bytes(&root_secret);
        let child_key = SigningKey::from_bytes(&child_secret);
        let foreign_key = SigningKey::from_bytes(&foreign_secret);
        prop_assume!(foreign_key.verifying_key().to_bytes() != root_key.verifying_key().to_bytes());

        let mut chain = make_root_chain(&root_key, scope.clone(), root_exp);
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), scope.as_slice());

        // Foreign signer cannot delegate.
        prop_assert!(matches!(
            chain.delegate(
                &foreign_key,
                child_key.verifying_key().to_bytes(),
                scope.clone(),
                root_exp - shrink,
            ),
            Err(EnvelopeError::Chain(_))
        ));

        // Attenuated delegation verifies.
        let child_scope: Vec<String> = scope.iter().take(1).cloned().collect();
        let child_exp = root_exp - shrink;
        prop_assert!(chain
            .delegate(
                &root_key,
                child_key.verifying_key().to_bytes(),
                child_scope.clone(),
                child_exp,
            )
            .is_ok());
        prop_assert!(chain.verify().is_ok());
        prop_assert_eq!(chain.holder(), child_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), child_scope.as_slice());
        let Ok(ids) = chain.cap_ids() else {
            return Err(TestCaseError::fail("cap_ids must succeed"));
        };
        prop_assert_eq!(ids.len(), 2);

        // Widening scope must fail verification.
        let mut widened = make_root_chain(&root_key, child_scope, root_exp);
        let mut wider = scope;
        wider.push("zzz.extra".to_owned());
        wider.sort();
        wider.dedup();
        prop_assert!(widened
            .delegate(&root_key, child_key.verifying_key().to_bytes(), wider, child_exp)
            .is_ok());
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));

        // Extending expiry past parent must fail verification.
        let mut extended = make_root_chain(&root_key, vec!["cap.a".to_owned()], root_exp);
        prop_assert!(extended
            .delegate(
                &root_key,
                child_key.verifying_key().to_bytes(),
                vec!["cap.a".to_owned()],
                root_exp + 1,
            )
            .is_ok());
        prop_assert!(matches!(extended.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn prop_envelope_sign_encode_decode_verify_and_tamper(
        secret in any::<[u8; 32]>(),
        foreign_secret in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        scope in arb_sorted_scope(),
        replay_nonce in 1_u64..=u64::MAX - 1,
        sig_idx in 0_usize..64,
        bit_mask in 1_u8..=255,
    ) {
        let key = SigningKey::from_bytes(&secret);
        let foreign = SigningKey::from_bytes(&foreign_secret);
        prop_assume!(foreign.verifying_key().to_bytes() != key.verifying_key().to_bytes());

        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer: key.verifying_key().to_bytes(),
            audience,
            reply_route_hash: None,
            capability_proof: make_root_chain(&key, scope, 0),
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload,
        };

        prop_assert!(matches!(
            fields.clone().sign(&foreign),
            Err(EnvelopeError::BadSignature)
        ));

        let Ok(env) = fields.sign(&key) else {
            return Err(TestCaseError::fail("issuer key must sign envelope"));
        };
        prop_assert!(env.verify().is_ok());

        let Ok(wire) = env.encode() else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::encode must succeed"));
        };
        let Ok(decoded) = CanonicalEnvelopeV1::decode(&wire) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::decode must round-trip"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert!(decoded.verify().is_ok());

        let mut with_extra = wire;
        with_extra.push(0);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&with_extra),
            Err(EnvelopeError::Malformed(_))
        ));

        // Signature tamper fails.
        let mut bad_sig = env.clone();
        bad_sig.signature.0[sig_idx] ^= bit_mask;
        prop_assert!(matches!(bad_sig.verify(), Err(EnvelopeError::BadSignature)));

        // Unsupported version fails.
        let mut bad_ver = env;
        bad_ver.fields.env_version = ENV_VERSION.wrapping_add(1);
        prop_assert!(matches!(
            bad_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(_))
        ));
    }

    #[test]
    fn prop_admission_window_revocation_dedup_conflict_and_nonce(
        secret in any::<[u8; 32]>(),
        env_id_a in any::<[u8; 16]>(),
        env_id_b in any::<[u8; 16]>(),
        not_before in 100_u64..=10_000,
        span in 10_u64..=10_000,
        nonce_a in 2_u64..=1_000,
    ) {
        prop_assume!(env_id_a != env_id_b);
        let key = SigningKey::from_bytes(&secret);
        let issuer = key.verifying_key().to_bytes();
        let expires = not_before + span;
        let chain = make_root_chain(&key, vec!["cap.sync".to_owned()], expires);

        let build = |id: [u8; 16], nonce: u64, payload: Vec<u8>| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: id,
                issuer,
                audience: AudienceV1::World([9; 32]),
                reply_route_hash: None,
                capability_proof: chain.clone(),
                body_kind: BodyKindV1::WorldAction,
                journal_link: None,
                not_before_ms: not_before,
                expires_at_ms: expires,
                replay_nonce: nonce,
                payload: PayloadV1::Inline(payload),
            }
            .sign(&key)
        };

        let Ok(env_a) = build(env_id_a, nonce_a, vec![1, 2, 3]) else {
            return Err(TestCaseError::fail("sign env_a"));
        };
        let Ok(env_conflict) = build(env_id_a, nonce_a + 1, vec![4, 5, 6]) else {
            return Err(TestCaseError::fail("sign env_conflict"));
        };
        let Ok(env_stale) = build(env_id_b, nonce_a - 1, vec![7, 8, 9]) else {
            return Err(TestCaseError::fail("sign env_stale"));
        };
        let Ok(env_zero) = build(env_id_b, 0, vec![0]) else {
            return Err(TestCaseError::fail("sign env_zero"));
        };

        let mut admission = Admission::new();
        prop_assert_eq!(
            admission.admit(&env_a, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        prop_assert_eq!(
            admission.admit(&env_a, expires + 1, |_| false),
            Err(AdmissionError::Expired(expires))
        );
        prop_assert!(matches!(
            admission.admit(&env_a, not_before, |_| true),
            Err(AdmissionError::Revoked(_))
        ));
        prop_assert_eq!(
            admission.admit(&env_zero, not_before, |_| false),
            Err(AdmissionError::UnorderedZeroNonce)
        );

        prop_assert_eq!(
            admission.admit(&env_a, not_before, |_| false),
            Ok(Admitted::Fresh)
        );
        prop_assert_eq!(
            admission.admit(&env_a, not_before, |_| false),
            Ok(Admitted::Duplicate)
        );
        prop_assert_eq!(
            admission.admit(&env_conflict, not_before, |_| false),
            Err(AdmissionError::Conflict)
        );
        prop_assert_eq!(
            admission.admit(&env_stale, not_before, |_| false),
            Err(AdmissionError::StaleNonce {
                nonce: nonce_a - 1,
                last: nonce_a,
            })
        );
    }

    #[test]
    fn prop_journal_buffer_releases_contiguous_prefix_and_detects_conflict(
        secret in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        p0 in proptest::collection::vec(any::<u8>(), 1..=16),
        p1 in proptest::collection::vec(any::<u8>(), 1..=16),
        p2 in proptest::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&secret);
        let issuer = key.verifying_key().to_bytes();
        let chain = make_root_chain(&key, vec!["cap.journal".to_owned()], 0);

        let make_entry = |seq: u64, prev_hash: [u8; 32], id_byte: u8, payload: Vec<u8>| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id: [id_byte; 16],
                issuer,
                audience: AudienceV1::Node([3; 32]),
                reply_route_hash: None,
                capability_proof: chain.clone(),
                body_kind: BodyKindV1::JournalAppend,
                journal_link: Some(JournalLinkV1 {
                    start_id,
                    prev_hash,
                    seq,
                }),
                not_before_ms: 0,
                expires_at_ms: 0,
                replay_nonce: 0,
                payload: PayloadV1::Inline(payload),
            }
            .sign(&key)
        };

        let Ok(e0) = make_entry(0, [0; 32], 1, p0) else {
            return Err(TestCaseError::fail("sign e0"));
        };
        let Ok(h0) = e0.content_hash() else {
            return Err(TestCaseError::fail("hash e0"));
        };
        let Ok(e1) = make_entry(1, h0, 2, p1) else {
            return Err(TestCaseError::fail("sign e1"));
        };
        let Ok(h1) = e1.content_hash() else {
            return Err(TestCaseError::fail("hash e1"));
        };
        let Ok(e2) = make_entry(2, h1, 3, p2) else {
            return Err(TestCaseError::fail("sign e2"));
        };
        let Ok(e1_conflict) = make_entry(1, h0, 99, vec![0xFF; 8]) else {
            return Err(TestCaseError::fail("sign e1_conflict"));
        };

        let mut buf = JournalBuffer::new(4);
        // Push seq 2, then seq 1: both stay buffered.
        let Ok(r2) = buf.push(e2.clone()) else {
            return Err(TestCaseError::fail("push e2"));
        };
        prop_assert!(r2.is_empty());
        prop_assert_eq!(buf.buffered_len(), 1);

        let Ok(r1) = buf.push(e1.clone()) else {
            return Err(TestCaseError::fail("push e1"));
        };
        prop_assert!(r1.is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Identical redelivery of buffered seq 1 is ignored.
        let Ok(r1_dup) = buf.push(e1.clone()) else {
            return Err(TestCaseError::fail("redeliver e1"));
        };
        prop_assert!(r1_dup.is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Different envelope at buffered seq 1 is rejected as JournalConflict.
        prop_assert_eq!(
            buf.push(e1_conflict),
            Err(JournalBufferError::JournalConflict(1))
        );

        // Pushing seq 0 releases [e0, e1, e2] in order and empties the buffer.
        let Ok(released) = buf.push(e0.clone()) else {
            return Err(TestCaseError::fail("push e0"));
        };
        prop_assert_eq!(released, vec![e0, e1, e2]);
        prop_assert_eq!(buf.buffered_len(), 0);
    }

    #[test]
    fn prop_unknown_carrier_fails_closed(
        suffix in proptest::collection::vec(b'a'..=b'z', 1..=12),
        min_tier in 0_u8..=3,
        encrypted in any::<bool>(),
    ) {
        let name = format!("unknown-carrier-{}", String::from_utf8(suffix).unwrap_or_default());
        prop_assert_eq!(
            check_carrier_floor(&name, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(name.clone()))
        );
        let route = ReplyRouteV1 {
            adapter: name.clone(),
            address: Vec::new(),
            min_security_tier: min_tier,
            correlation: None,
        };
        prop_assert_eq!(
            check_reply_route_floor(&route),
            Err(EnvelopeError::UnknownCarrier(name))
        );
    }
}
