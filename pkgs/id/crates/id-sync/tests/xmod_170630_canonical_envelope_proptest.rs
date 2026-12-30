//! Complementary property-based tests for `id_sync::canonical_envelope` (#5808, #21548).
//!
//! Covers `ReplyRouteV1` canonical postcard round-trips and trailing-byte rejection,
//! `CapabilityChainV1` monotonic attenuation and holder verification,
//! `CanonicalEnvelopeV1` sign/encode/decode/verify/tamper resistance,
//! `Admission` validity windows, revocation, dedup/conflict, stale-nonce, and
//! journal-chain invariants, `JournalBuffer` out-of-order release/conflict/fork
//! atomicity, and fail-closed `check_carrier_floor` unknown-carrier handling.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
};
use proptest::prelude::*;

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9._-]{1,16}".prop_map(AudienceV1::GraphNamespace),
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
        prop::collection::vec(any::<u8>(), 0..=48).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(blake3, len)| PayloadV1::BlobRef {
            blake3,
            len,
        }),
    ]
}

fn root_chain(key: &SigningKey, root_expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: key.verifying_key().to_bytes(),
        root_scope: vec!["read".to_owned(), "write".to_owned()],
        root_expires_at_ms,
        links: Vec::new(),
    }
}

fn make_fields(
    key: &SigningKey,
    envelope_id: [u8; 16],
    audience: AudienceV1,
    body_kind: BodyKindV1,
    journal_link: Option<JournalLinkV1>,
    not_before_ms: u64,
    expires_at_ms: u64,
    replay_nonce: u64,
    payload: PayloadV1,
) -> EnvelopeFieldsV1 {
    EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer: key.verifying_key().to_bytes(),
        audience,
        reply_route_hash: None,
        capability_proof: root_chain(key, expires_at_ms),
        body_kind,
        journal_link,
        not_before_ms,
        expires_at_ms,
        replay_nonce,
        payload,
    }
}

proptest! {
    #[test]
    fn prop_reply_route_canonical_roundtrip_and_trailing_bytes(
        adapter in "[a-z0-9-]{1,16}",
        address in prop::collection::vec(any::<u8>(), 0..=32),
        min_security_tier in any::<u8>(),
        correlation in prop::option::of(prop::collection::vec(any::<u8>(), 0..=16)),
        extra_byte in any::<u8>(),
    ) {
        let route = ReplyRouteV1 {
            adapter,
            address,
            min_security_tier,
            correlation,
        };
        let encoded = route.encode();
        prop_assert!(encoded.is_ok());
        if let Ok(bytes) = encoded {
            let decoded = ReplyRouteV1::decode(&bytes);
            prop_assert_eq!(decoded, Ok(route.clone()));

            // Appending trailing bytes must fail canonical decode.
            let mut trailing = bytes.clone();
            trailing.push(extra_byte);
            prop_assert!(matches!(
                ReplyRouteV1::decode(&trailing),
                Err(EnvelopeError::Malformed(_))
            ));

            // Truncating any non-empty encoding must fail decode.
            if !bytes.is_empty() {
                let truncated = &bytes[..bytes.len() - 1];
                prop_assert!(ReplyRouteV1::decode(truncated).is_err());
            }
        }

        // Hash is deterministic and sensitive to min_security_tier.
        let h1 = route.hash();
        let h2 = route.hash();
        prop_assert!(h1.is_ok());
        prop_assert_eq!(&h1, &h2);
        let mut modified = route;
        modified.min_security_tier = modified.min_security_tier.wrapping_add(1);
        prop_assert_ne!(h1.ok(), modified.hash().ok());
    }

    #[test]
    fn prop_capability_chain_attenuation_and_rejection(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        leaf_seed in any::<[u8; 32]>(),
        base_exp in 1_000u64..=10_000_000,
        d1 in 0u64..=500,
        d2 in 0u64..=500,
    ) {
        prop_assume!(root_seed != mid_seed && mid_seed != leaf_seed && root_seed != leaf_seed);

        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let leaf_key = SigningKey::from_bytes(&leaf_seed);

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            root_expires_at_ms: base_exp + d1 + d2,
            links: Vec::new(),
        };

        // Non-holder cannot delegate.
        prop_assert!(matches!(
            chain.delegate(&mid_key, leaf_key.verifying_key().to_bytes(), vec!["a".to_owned()], base_exp),
            Err(EnvelopeError::Chain(_))
        ));

        // Valid 2-hop attenuation succeeds.
        prop_assert_eq!(
            chain.delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                vec!["a".to_owned(), "b".to_owned()],
                base_exp + d1,
            ),
            Ok(())
        );
        prop_assert_eq!(
            chain.delegate(
                &mid_key,
                leaf_key.verifying_key().to_bytes(),
                vec!["a".to_owned()],
                base_exp,
            ),
            Ok(())
        );
        prop_assert_eq!(chain.holder(), leaf_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), &["a".to_owned()]);
        prop_assert_eq!(chain.verify(), Ok(()));

        let ids = chain.cap_ids();
        prop_assert!(ids.is_ok());
        if let Ok(list) = ids {
            prop_assert_eq!(list.len(), 3);
        }

        // Widening scope in a link fails verification.
        let mut widened = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["a".to_owned()],
            root_expires_at_ms: base_exp + d1,
            links: Vec::new(),
        };
        prop_assert_eq!(
            widened.delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                vec!["a".to_owned(), "z".to_owned()],
                base_exp,
            ),
            Ok(())
        );
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));

        // Expiry outliving parent fails verification.
        let mut outliving = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: vec!["a".to_owned()],
            root_expires_at_ms: base_exp,
            links: Vec::new(),
        };
        prop_assert_eq!(
            outliving.delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                vec!["a".to_owned()],
                base_exp + 1,
            ),
            Ok(())
        );
        prop_assert!(matches!(outliving.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn prop_canonical_envelope_roundtrip_verify_and_tamper(
        key_seed in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        not_before_ms in 0u64..=10_000,
        expires_at_ms in 10_001u64..=1_000_000,
        replay_nonce in 1u64..=1_000_000,
        sig_flip_idx in 0usize..64,
        bad_ver in 2u16..=500,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let fields = make_fields(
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
        let signed = fields.sign(&key);
        prop_assert!(signed.is_ok());
        if let Ok(env) = signed {
            prop_assert_eq!(env.verify(), Ok(()));

            let encoded = env.encode();
            prop_assert!(encoded.is_ok());
            if let Ok(bytes) = encoded {
                prop_assert_eq!(CanonicalEnvelopeV1::decode(&bytes), Ok(env.clone()));
                let mut trailing = bytes;
                trailing.push(0xAA);
                prop_assert!(matches!(
                    CanonicalEnvelopeV1::decode(&trailing),
                    Err(EnvelopeError::Malformed(_))
                ));
            }

            // Flipping any signature byte fails strict verification.
            let mut bad_sig = env.clone();
            bad_sig.signature.0[sig_flip_idx] ^= 0x01;
            prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

            // Wrong env_version fails with UnsupportedVersion before signature check.
            let mut wrong_ver = env;
            wrong_ver.fields.env_version = bad_ver;
            prop_assert_eq!(
                wrong_ver.verify(),
                Err(EnvelopeError::UnsupportedVersion(bad_ver))
            );
        }
    }

    #[test]
    fn prop_admission_validity_revocation_nonce_and_dedup(
        key_seed in any::<[u8; 32]>(),
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        id3 in any::<[u8; 16]>(),
        not_before in 100u64..=5_000,
        window_len in 100u64..=5_000,
        nonce1 in 2u64..=10_000,
        nonce_step in 1u64..=1_000,
    ) {
        prop_assume!(id1 != id2 && id2 != id3 && id1 != id3);
        let key = SigningKey::from_bytes(&key_seed);
        let audience = AudienceV1::World([9u8; 32]);
        let expires = not_before + window_len;
        let now = not_before + 10;

        let e1 = make_fields(
            &key,
            id1,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1,
            PayloadV1::Inline(vec![1]),
        )
        .sign(&key);
        let e1_conflict = make_fields(
            &key,
            id1,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1 + 1,
            PayloadV1::Inline(vec![2]),
        )
        .sign(&key);
        let e_stale = make_fields(
            &key,
            id2,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1 - 1,
            PayloadV1::Inline(vec![3]),
        )
        .sign(&key);
        let e_next = make_fields(
            &key,
            id3,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce1 + nonce_step,
            PayloadV1::Inline(vec![4]),
        )
        .sign(&key);
        let e_zero = make_fields(
            &key,
            [0xEE; 16],
            audience,
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            0,
            PayloadV1::Inline(vec![5]),
        )
        .sign(&key);

        if let (Ok(env1), Ok(env_conf), Ok(env_stale), Ok(env_next), Ok(env_zero)) =
            (e1, e1_conflict, e_stale, e_next, e_zero)
        {
            let mut admission = Admission::new();

            // Time-window boundaries.
            prop_assert_eq!(
                admission.admit(&env1, not_before - 1, |_| false),
                Err(AdmissionError::NotYetValid(not_before))
            );
            prop_assert_eq!(
                admission.admit(&env1, expires + 1, |_| false),
                Err(AdmissionError::Expired(expires))
            );

            // Capability revocation check.
            if let Ok(caps) = env1.fields.capability_proof.cap_ids() {
                if let Some(root_cap) = caps.first().copied() {
                    prop_assert_eq!(
                        admission.admit(&env1, now, |c| *c == root_cap),
                        Err(AdmissionError::Revoked(root_cap))
                    );
                }
            }

            // Unordered zero nonce rejected.
            prop_assert_eq!(
                admission.admit(&env_zero, now, |_| false),
                Err(AdmissionError::UnorderedZeroNonce)
            );

            // Fresh -> Duplicate -> Conflict -> StaleNonce -> Fresh.
            prop_assert_eq!(admission.admit(&env1, now, |_| false), Ok(Admitted::Fresh));
            prop_assert_eq!(admission.admit(&env1, now, |_| false), Ok(Admitted::Duplicate));
            prop_assert_eq!(
                admission.admit(&env_conf, now, |_| false),
                Err(AdmissionError::Conflict)
            );
            prop_assert_eq!(
                admission.admit(&env_stale, now, |_| false),
                Err(AdmissionError::StaleNonce {
                    nonce: nonce1 - 1,
                    last: nonce1,
                })
            );
            prop_assert_eq!(admission.admit(&env_next, now, |_| false), Ok(Admitted::Fresh));
        }
    }

    #[test]
    fn prop_journal_buffer_out_of_order_release_and_admission_ordering(
        key_seed in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        p0 in prop::collection::vec(any::<u8>(), 1..=16),
        p1 in prop::collection::vec(any::<u8>(), 1..=16),
        p2 in prop::collection::vec(any::<u8>(), 1..=16),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let audience = AudienceV1::GraphNamespace("ns-test".to_owned());

        let env0 = make_fields(
            &key,
            [1u8; 16],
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
        )
        .sign(&key);

        if let Ok(e0) = env0 {
            if let Ok(h0) = e0.content_hash() {
                let env1 = make_fields(
                    &key,
                    [2u8; 16],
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
                    PayloadV1::Inline(p1),
                )
                .sign(&key);

                if let Ok(e1) = env1 {
                    if let Ok(h1) = e1.content_hash() {
                        let env2 = make_fields(
                            &key,
                            [3u8; 16],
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
                        )
                        .sign(&key);

                        if let Ok(e2) = env2 {
                            // Out-of-order push into JournalBuffer releases all 3 once seq 0 arrives.
                            let mut buf = JournalBuffer::new(4);
                            prop_assert_eq!(buf.push(e2.clone()), Ok(Vec::new()));
                            prop_assert_eq!(buf.buffered_len(), 1);
                            prop_assert_eq!(buf.push(e1.clone()), Ok(Vec::new()));
                            prop_assert_eq!(buf.buffered_len(), 2);
                            // Identical redelivery of waiting entry is a no-op.
                            prop_assert_eq!(buf.push(e1.clone()), Ok(Vec::new()));
                            prop_assert_eq!(buf.buffered_len(), 2);

                            let released = buf.push(e0.clone());
                            prop_assert_eq!(released, Ok(vec![e0.clone(), e1.clone(), e2]));
                            prop_assert_eq!(buf.buffered_len(), 0);

                            // Admission rejects seq 1 before seq 0 with JournalGap, then accepts 0 -> 1.
                            let mut admission = Admission::new();
                            prop_assert_eq!(
                                admission.admit(&e1, 100, |_| false),
                                Err(AdmissionError::JournalGap {
                                    expected: 0,
                                    received: 1,
                                })
                            );
                            prop_assert_eq!(
                                admission.admit(&e0, 100, |_| false),
                                Ok(Admitted::Fresh)
                            );
                            prop_assert_eq!(
                                admission.admit(&e1, 100, |_| false),
                                Ok(Admitted::Fresh)
                            );

                            // Non-JournalAppend envelope is rejected by JournalBuffer.
                            if let Ok(non_journal) = make_fields(
                                &key,
                                [4u8; 16],
                                audience,
                                BodyKindV1::WorldAction,
                                None,
                                0,
                                0,
                                1,
                                PayloadV1::Inline(vec![9]),
                            )
                            .sign(&key)
                            {
                                prop_assert_eq!(
                                    buf.push(non_journal),
                                    Err(JournalBufferError::MissingJournalLink)
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn prop_check_carrier_floor_unknown_carrier_fails_closed(
        suffix in "[a-z0-9]{1,12}",
        min_tier in any::<u8>(),
        encrypted in any::<bool>(),
    ) {
        let unknown = format!("unregistered-carrier-{suffix}");
        prop_assert_eq!(
            check_carrier_floor(&unknown, min_tier, encrypted),
            Err(EnvelopeError::UnknownCarrier(unknown))
        );
    }
}
