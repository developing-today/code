//! Property-based audit tests for `id_sync::canonical_envelope` (Run 195).
//!
//! Covers `ReplyRouteV1` exact round-trips and hashing, carrier security-tier
//! floors, `CapabilityChainV1` delegation attenuation and verification,
//! `CanonicalEnvelopeV1` signing/encoding/tamper detection, `Admission`
//! validity-window/replay/duplicate/revocation contracts, and `JournalBuffer`
//! out-of-order reassembly (Refs #21548, #5808, #4406, #25105).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admitted, Admission, AdmissionError, AudienceV1, BodyKindV1, CapabilityChainV1,
    CanonicalEnvelopeV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use proptest::prelude::*;

fn audience_strategy() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,24}".prop_map(AudienceV1::GraphNamespace),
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
        prop::collection::vec(any::<u8>(), 0..=64).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(blake3, len)| PayloadV1::BlobRef {
            blake3,
            len,
        }),
    ]
}

fn root_chain(key: &SigningKey, scope: Vec<String>, expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: key.verifying_key().to_bytes(),
        root_scope: scope,
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

fn make_signed_envelope(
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
        capability_proof: root_chain(key, vec!["cap.read".to_owned()], expires_at_ms),
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload,
    };
    fields.sign(key).expect("signing valid envelope succeeds")
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    #[test]
    fn prop_reply_route_encode_decode_hash_and_trailing_bytes(
        adapter in "[a-z0-9_-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..=48),
        min_security_tier in 0u8..=4,
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..=32)),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode().expect("route encodes");
        let decoded = ReplyRouteV1::decode(&encoded).expect("route decodes");
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash().unwrap(), decoded.hash().unwrap());

        let mut with_trailing = encoded;
        with_trailing.extend_from_slice(&trailing);
        let err = ReplyRouteV1::decode(&with_trailing).unwrap_err();
        prop_assert!(matches!(err, EnvelopeError::Malformed(_)));
    }

    #[test]
    fn prop_carrier_floor_and_reply_route_floor_invariants(
        min_tier in 0u8..=4,
        unknown_suffix in "[a-z0-9]{4,12}",
    ) {
        // "https-sse" is a registered tier-2 carrier.
        let unencrypted = check_carrier_floor("https-sse", min_tier, false);
        if min_tier <= 2 {
            prop_assert_eq!(unencrypted, Ok(2));
        } else {
            prop_assert_eq!(
                unencrypted,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: "https-sse".to_owned(),
                    tier: 2,
                    required: min_tier,
                })
            );
        }

        // End-to-end payload encryption lifts effective confidentiality tier to 3.
        let encrypted = check_carrier_floor("https-sse", min_tier, true);
        if min_tier <= 3 {
            prop_assert_eq!(encrypted, Ok(3));
        } else {
            prop_assert_eq!(
                encrypted,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: "https-sse".to_owned(),
                    tier: 2,
                    required: min_tier,
                })
            );
        }

        let route = ReplyRouteV1 {
            adapter: "https-sse".to_owned(),
            address: vec![1, 2, 3],
            min_security_tier: min_tier,
            correlation: None,
        };
        prop_assert_eq!(check_reply_route_floor(&route).is_ok(), min_tier <= 2);

        let unknown_name = format!("nonexistent-carrier-{unknown_suffix}");
        prop_assert_eq!(
            check_carrier_floor(&unknown_name, 0, false),
            Err(EnvelopeError::UnknownCarrier(unknown_name))
        );
    }

    #[test]
    fn prop_capability_chain_delegation_attenuation_and_wrong_signer(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        root_exp in 1_000u64..1_000_000u64,
        mid_delta in 0u64..500u64,
        leaf_delta in 0u64..500u64,
    ) {
        prop_assume!(root_seed != mid_seed && mid_seed != leaf_seed && root_seed != leaf_seed);
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let mid_exp = root_exp.saturating_sub(mid_delta);
        let leaf_exp = mid_exp.saturating_sub(leaf_delta);

        let mut chain = root_chain(
            &root_key,
            vec!["cap.read".to_owned(), "cap.write".to_owned()],
            root_exp,
        );
        prop_assert_eq!(chain.holder(), root_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.cap_ids().unwrap().len(), 1);
        prop_assert_eq!(chain.verify(), Ok(()));

        // Non-holder cannot delegate.
        let wrong = chain.delegate(
            &mid_key,
            leaf_key.verifying_key().to_bytes(),
            vec!["cap.read".to_owned()],
            mid_exp,
        );
        prop_assert!(matches!(wrong, Err(EnvelopeError::Chain(_))));

        // Valid 2-hop attenuating delegation.
        chain
            .delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                vec!["cap.read".to_owned(), "cap.write".to_owned()],
                mid_exp,
            )
            .expect("root delegates to mid");
        chain
            .delegate(
                &mid_key,
                leaf_key.verifying_key().to_bytes(),
                vec!["cap.read".to_owned()],
                leaf_exp,
            )
            .expect("mid delegates to leaf");

        prop_assert_eq!(chain.holder(), leaf_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), &["cap.read".to_owned()]);
        prop_assert_eq!(chain.cap_ids().unwrap().len(), 3);
        prop_assert_eq!(chain.verify(), Ok(()));
    }

    #[test]
    fn prop_envelope_sign_verify_encode_decode_and_tamper_detection(
        seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in audience_strategy(),
        body_kind in body_kind_strategy(),
        not_before_ms in 0u64..100_000u64,
        span_ms in 1u64..100_000u64,
        replay_nonce in 1u64..1_000_000u64,
        payload in payload_strategy(),
        bad_version in 2u16..100u16,
    ) {
        let key = SigningKey::from_bytes(&seed);
        let expires_at_ms = not_before_ms + span_ms;
        let env = make_signed_envelope(
            &key,
            envelope_id,
            audience,
            body_kind,
            None,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
        );

        prop_assert_eq!(env.verify(), Ok(()));
        let encoded = env.encode().expect("envelope encodes");
        let decoded = CanonicalEnvelopeV1::decode(&encoded).expect("envelope decodes");
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(env.content_hash().unwrap(), decoded.content_hash().unwrap());

        // Trailing bytes rejected.
        let mut trailed = encoded;
        trailed.push(0xAA);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&trailed),
            Err(EnvelopeError::Malformed(_))
        ));

        // Wrong version rejected on verify.
        let mut wrong_ver = env.clone();
        wrong_ver.fields.env_version = bad_version;
        prop_assert_eq!(
            wrong_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );

        // Mutating replay_nonce breaks the Ed25519 signature.
        let mut tampered = env;
        tampered.fields.replay_nonce = tampered.fields.replay_nonce.wrapping_add(1);
        prop_assert_eq!(tampered.verify(), Err(EnvelopeError::BadSignature));
    }

    #[test]
    fn prop_admission_window_replay_duplicate_conflict_and_revocation(
        seed in any::<[u8; 32]>(),
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        not_before_ms in 100u64..10_000u64,
        span_ms in 100u64..10_000u64,
        nonce1 in 1u64..500u64,
        nonce_step in 1u64..500u64,
    ) {
        prop_assume!(id1 != id2);
        let key = SigningKey::from_bytes(&seed);
        let expires_at_ms = not_before_ms + span_ms;
        let now_ms = not_before_ms + (span_ms / 2);

        let env1 = make_signed_envelope(
            &key,
            id1,
            AudienceV1::World([7u8; 32]),
            BodyKindV1::WorldAction,
            None,
            not_before_ms,
            expires_at_ms,
            nonce1,
            PayloadV1::Inline(vec![1, 2, 3]),
        );

        let mut admission = Admission::new();
        // Before not_before_ms -> NotYetValid.
        prop_assert_eq!(
            admission.admit(&env1, not_before_ms - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before_ms))
        );
        // After expires_at_ms -> Expired.
        prop_assert_eq!(
            admission.admit(&env1, expires_at_ms + 1, |_| false),
            Err(AdmissionError::Expired(expires_at_ms))
        );
        // Revoked root capability -> Revoked.
        let root_id = env1.fields.capability_proof.root_cap_id().unwrap();
        prop_assert_eq!(
            admission.admit(&env1, now_ms, |cap| *cap == root_id),
            Err(AdmissionError::Revoked(root_id))
        );
        // Zero nonce without journal link -> UnorderedZeroNonce.
        let zero_nonce_env = make_signed_envelope(
            &key,
            id2,
            AudienceV1::World([7u8; 32]),
            BodyKindV1::WorldAction,
            None,
            not_before_ms,
            expires_at_ms,
            0,
            PayloadV1::Inline(vec![9]),
        );
        prop_assert_eq!(
            admission.admit(&zero_nonce_env, now_ms, |_| false),
            Err(AdmissionError::UnorderedZeroNonce)
        );

        // Fresh admission then identical duplicate redelivery.
        prop_assert_eq!(
            admission.admit(&env1, now_ms, |_| false),
            Ok(Admitted::Fresh)
        );
        prop_assert_eq!(
            admission.admit(&env1, now_ms, |_| false),
            Ok(Admitted::Duplicate)
        );

        // Same envelope_id with different payload -> Conflict.
        let conflict_env = make_signed_envelope(
            &key,
            id1,
            AudienceV1::World([7u8; 32]),
            BodyKindV1::WorldAction,
            None,
            not_before_ms,
            expires_at_ms,
            nonce1 + nonce_step,
            PayloadV1::Inline(vec![4, 5, 6]),
        );
        prop_assert_eq!(
            admission.admit(&conflict_env, now_ms, |_| false),
            Err(AdmissionError::Conflict)
        );

        // Stale nonce (equal to last admitted) with fresh envelope_id -> StaleNonce.
        let stale_env = make_signed_envelope(
            &key,
            id2,
            AudienceV1::World([7u8; 32]),
            BodyKindV1::WorldAction,
            None,
            not_before_ms,
            expires_at_ms,
            nonce1,
            PayloadV1::Inline(vec![7, 8]),
        );
        prop_assert_eq!(
            admission.admit(&stale_env, now_ms, |_| false),
            Err(AdmissionError::StaleNonce {
                nonce: nonce1,
                last: nonce1,
            })
        );
    }

    #[test]
    fn prop_journal_buffer_reorders_out_of_order_entries_and_rejects_non_journal(
        seed in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        p0 in prop::collection::vec(any::<u8>(), 1..=16),
        p1 in prop::collection::vec(any::<u8>(), 1..=16),
        p2 in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let audience = AudienceV1::World([11u8; 32]);

        let non_journal = make_signed_envelope(
            &key,
            [1u8; 16],
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            0,
            10_000,
            1,
            PayloadV1::Inline(p0.clone()),
        );
        let mut buf = JournalBuffer::new(16);
        prop_assert_eq!(
            buf.push(non_journal),
            Err(JournalBufferError::MissingJournalLink)
        );

        let e0 = make_signed_envelope(
            &key,
            [10u8; 16],
            audience.clone(),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: [0u8; 32],
                seq: 0,
            }),
            0,
            10_000,
            0,
            PayloadV1::Inline(p0),
        );
        let h0 = e0.content_hash().unwrap();
        let e1 = make_signed_envelope(
            &key,
            [11u8; 16],
            audience.clone(),
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h0,
                seq: 1,
            }),
            0,
            10_000,
            0,
            PayloadV1::Inline(p1),
        );
        let h1 = e1.content_hash().unwrap();
        let e2 = make_signed_envelope(
            &key,
            [12u8; 16],
            audience,
            BodyKindV1::JournalAppend,
            Some(JournalLinkV1 {
                start_id,
                prev_hash: h1,
                seq: 2,
            }),
            0,
            10_000,
            0,
            PayloadV1::Inline(p2),
        );

        // Push seq 2, then seq 1, then duplicate seq 1 -> all wait until seq 0 arrives.
        prop_assert!(buf.push(e2.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 1);
        prop_assert!(buf.push(e1.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);
        prop_assert!(buf.push(e1.clone()).unwrap().is_empty());
        prop_assert_eq!(buf.buffered_len(), 2);

        // Pushing genesis seq 0 releases [e0, e1, e2] in strict order.
        let released = buf.push(e0.clone()).unwrap();
        prop_assert_eq!(released, vec![e0, e1, e2]);
        prop_assert_eq!(buf.buffered_len(), 0);
    }
}
