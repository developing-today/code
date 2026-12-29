//! Property-based tests for `id_sync::canonical_envelope`.
//!
//! Covers canonical postcard round-trips and trailing/truncated byte rejection,
//! carrier security floor checks (`check_carrier_floor`, `check_reply_route_floor`),
//! Ed25519 envelope signing/verification and tamper refusal, capability chain
//! attenuation and widening refusal, receipt-time admission invariants (validity
//! window, revocation, deduplication, conflict, nonce monotonicity), and
//! out-of-order `JournalBuffer` reassembly and bounds.
//!
//! ABI boundary note: pure Rust property-based test suite for
//! `id_sync::canonical_envelope`. Exports no FFI symbols or Roc host shims;
//! host ABI contracts live in `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CanonicalEnvelopeV1,
    CapabilityChainV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor,
};
use id_sync::wire_frame::carrier::security_tier_of;
use proptest::prelude::*;

const REGISTERED_CARRIERS: &[&str] = &[
    "quic",
    "tor",
    "wss",
    "mqtt",
    "rest",
    "https-sse",
    "email",
    "idbundle",
];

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

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set("[a-z]{1,8}", 1..=6).prop_map(|set| set.into_iter().collect())
}

fn arb_reply_route() -> impl Strategy<Value = ReplyRouteV1> {
    (
        "[a-z0-9-]{1,16}",
        prop::collection::vec(any::<u8>(), 0..48),
        0_u8..=5_u8,
        prop::option::of(prop::collection::vec(any::<u8>(), 0..32)),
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
    root_scope: Vec<String>,
) -> Result<CanonicalEnvelopeV1, EnvelopeError> {
    let issuer = key.verifying_key().to_bytes();
    let fields = EnvelopeFieldsV1 {
        env_version: ENV_VERSION,
        envelope_id,
        issuer,
        audience,
        reply_route_hash: None,
        capability_proof: CapabilityChainV1 {
            root_issuer: issuer,
            root_scope,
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
    fields.sign(key)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_roundtrip_and_canonical_rejection(
        route in arb_reply_route(),
        trailing in prop::collection::vec(any::<u8>(), 1..=8),
    ) {
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode failed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash(), decoded.hash());

        let mut with_trailing = encoded.clone();
        with_trailing.extend_from_slice(&trailing);
        prop_assert!(matches!(
            ReplyRouteV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        if !encoded.is_empty() {
            let truncated = &encoded[..encoded.len() - 1];
            prop_assert!(matches!(
                ReplyRouteV1::decode(truncated),
                Err(EnvelopeError::Malformed(_))
            ));
        }
    }

    #[test]
    fn carrier_floor_registered_and_fail_closed_unknown(
        carrier_idx in 0..REGISTERED_CARRIERS.len(),
        min_tier in 0_u8..=5_u8,
        payload_encrypted in any::<bool>(),
        unknown_suffix in "[a-z0-9]{1,12}",
    ) {
        let name = REGISTERED_CARRIERS[carrier_idx];
        let Some(tier) = security_tier_of(name) else {
            return Err(TestCaseError::fail("registered carrier missing tier"));
        };
        let effective = if payload_encrypted { tier.max(3) } else { tier };

        let result = check_carrier_floor(name, min_tier, payload_encrypted);
        if min_tier <= effective {
            prop_assert_eq!(result, Ok(effective));
        } else {
            prop_assert_eq!(
                result,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: name.to_owned(),
                    tier,
                    required: min_tier,
                })
            );
        }

        let route = ReplyRouteV1 {
            adapter: name.to_owned(),
            address: Vec::new(),
            min_security_tier: min_tier,
            correlation: None,
        };
        let route_res = check_reply_route_floor(&route);
        if min_tier <= tier {
            prop_assert_eq!(route_res, Ok(()));
        } else {
            prop_assert!(matches!(route_res, Err(EnvelopeError::CarrierDowngrade { .. })), "expected Err(CarrierDowngrade)");
        }

        let unknown = format!("unknown-{unknown_suffix}");
        prop_assert_eq!(
            check_carrier_floor(&unknown, min_tier, payload_encrypted),
            Err(EnvelopeError::UnknownCarrier(unknown))
        );
    }

    #[test]
    fn envelope_sign_verify_roundtrip_and_tamper_refusal(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        root_scope in arb_sorted_scope(),
        not_before_ms in any::<u64>(),
        expires_at_ms in any::<u64>(),
        replay_nonce in any::<u64>(),
        bit_pos in 0_usize..512_usize,
        bad_version in any::<u16>().prop_filter("non-v1", |v| *v != ENV_VERSION),
    ) {
        let key_a = SigningKey::from_bytes(&seed_a);
        let Ok(env) = make_signed_envelope(
            &key_a,
            envelope_id,
            audience,
            body_kind,
            None,
            not_before_ms,
            expires_at_ms,
            replay_nonce,
            payload,
            root_scope,
        ) else {
            return Err(TestCaseError::fail("EnvelopeFieldsV1::sign failed"));
        };

        prop_assert_eq!(env.verify(), Ok(()));

        let Ok(encoded) = env.encode() else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::encode failed"));
        };
        let Ok(decoded) = CanonicalEnvelopeV1::decode(&encoded) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &env);
        prop_assert_eq!(decoded.content_hash(), env.content_hash());

        let mut with_trailing = encoded;
        with_trailing.push(0x00);
        prop_assert!(matches!(
            CanonicalEnvelopeV1::decode(&with_trailing),
            Err(EnvelopeError::Malformed(_))
        ));

        let mut bad_sig = env.clone();
        let byte_idx = bit_pos / 8;
        let bit_mask = 1_u8 << (bit_pos % 8);
        bad_sig.signature.0[byte_idx] ^= bit_mask;
        prop_assert_eq!(bad_sig.verify(), Err(EnvelopeError::BadSignature));

        let mut wrong_ver = env.clone();
        wrong_ver.fields.env_version = bad_version;
        prop_assert_eq!(
            wrong_ver.verify(),
            Err(EnvelopeError::UnsupportedVersion(bad_version))
        );

        let key_b = SigningKey::from_bytes(&seed_b);
        if key_b.verifying_key() != key_a.verifying_key() {
            prop_assert_eq!(
                env.fields.sign(&key_b),
                Err(EnvelopeError::BadSignature)
            );
        }
    }

    #[test]
    fn capability_chain_monotonic_attenuation_and_widening_refusal(
        root_seed in any::<[u8; 32]>(),
        mid_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        root_scope in arb_sorted_scope(),
        keep_mask in any::<u8>(),
        root_expiry in 0_u64..1_000_000_u64,
        delta in 0_u64..10_000_u64,
    ) {
        let root_key = SigningKey::from_bytes(&root_seed);
        let mid_key = SigningKey::from_bytes(&mid_seed);
        let other_key = SigningKey::from_bytes(&other_seed);

        let sub_scope: Vec<String> = root_scope
            .iter()
            .enumerate()
            .filter(|(idx, _)| (keep_mask & (1_u8 << (idx % 8))) != 0)
            .map(|(_, s)| s.clone())
            .collect();

        let valid_link_expiry = if root_expiry == 0 {
            delta
        } else {
            let narrowed = root_expiry.saturating_sub(delta);
            if narrowed == 0 { 1 } else { narrowed }
        };

        let mut chain = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert!(chain
            .delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                sub_scope.clone(),
                valid_link_expiry,
            )
            .is_ok());
        prop_assert_eq!(chain.verify(), Ok(()));
        prop_assert_eq!(chain.holder(), mid_key.verifying_key().to_bytes());
        prop_assert_eq!(chain.effective_scope(), sub_scope.as_slice());
        let Ok(cap_ids) = chain.cap_ids() else {
            return Err(TestCaseError::fail("cap_ids failed"));
        };
        prop_assert_eq!(cap_ids.len(), 2);

        if other_key.verifying_key() != mid_key.verifying_key() {
            prop_assert!(matches!(
                chain.delegate(&other_key, root_key.verifying_key().to_bytes(), Vec::new(), 1),
                Err(EnvelopeError::Chain(_))
            ));
        }

        // Scope widening must fail verification.
        let mut widened_set: BTreeSet<String> = root_scope.iter().cloned().collect();
        widened_set.insert("zz_extra_ungranted_ability".to_owned());
        let widened_scope: Vec<String> = widened_set.into_iter().collect();
        let mut widened = CapabilityChainV1 {
            root_issuer: root_key.verifying_key().to_bytes(),
            root_scope: root_scope.clone(),
            root_expires_at_ms: root_expiry,
            links: Vec::new(),
        };
        prop_assert!(widened
            .delegate(
                &root_key,
                mid_key.verifying_key().to_bytes(),
                widened_scope,
                valid_link_expiry,
            )
            .is_ok());
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));

        // Expiry widening over a bounded root must fail verification.
        if root_expiry > 0 && root_expiry < u64::MAX {
            let mut outliving = CapabilityChainV1 {
                root_issuer: root_key.verifying_key().to_bytes(),
                root_scope,
                root_expires_at_ms: root_expiry,
                links: Vec::new(),
            };
            prop_assert!(outliving
                .delegate(
                    &root_key,
                    mid_key.verifying_key().to_bytes(),
                    sub_scope,
                    root_expiry + 1,
                )
                .is_ok());
            prop_assert!(matches!(outliving.verify(), Err(EnvelopeError::Chain(_))));
        }
    }

    #[test]
    fn admission_window_revocation_dedup_conflict_and_nonce_order(
        seed in any::<[u8; 32]>(),
        env_id_1 in any::<[u8; 16]>(),
        env_id_2 in any::<[u8; 16]>(),
        audience in arb_audience(),
        not_before in 100_u64..10_000_u64,
        span in 10_u64..10_000_u64,
        nonce in 1_u64..1_000_000_u64,
        payload_1 in prop::collection::vec(any::<u8>(), 1..32),
        payload_2 in prop::collection::vec(any::<u8>(), 1..32),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let expires = not_before + span;
        let now = not_before + (span / 2);

        let Ok(env1) = make_signed_envelope(
            &key,
            env_id_1,
            audience.clone(),
            BodyKindV1::WorldAction,
            None,
            not_before,
            expires,
            nonce,
            PayloadV1::Inline(payload_1.clone()),
            vec!["act".to_owned()],
        ) else {
            return Err(TestCaseError::fail("sign env1 failed"));
        };

        let mut admission = Admission::new();

        // Before not_before_ms -> NotYetValid
        prop_assert_eq!(
            admission.admit(&env1, not_before - 1, |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        // After expires_at_ms -> Expired
        prop_assert_eq!(
            admission.admit(&env1, expires + 1, |_| false),
            Err(AdmissionError::Expired(expires))
        );
        // Revoked root capability -> Revoked
        let Ok(root_cap) = env1.fields.capability_proof.root_cap_id() else {
            return Err(TestCaseError::fail("root_cap_id failed"));
        };
        prop_assert_eq!(
            admission.admit(&env1, now, |id| *id == root_cap),
            Err(AdmissionError::Revoked(root_cap))
        );

        // Fresh admission then identical redelivery -> Duplicate
        prop_assert_eq!(admission.admit(&env1, now, |_| false), Ok(Admitted::Fresh));
        prop_assert_eq!(
            admission.admit(&env1, now, |_| false),
            Ok(Admitted::Duplicate)
        );

        // Different payload under same envelope_id -> Conflict
        if payload_2 != payload_1 {
            let Ok(conflict_env) = make_signed_envelope(
                &key,
                env_id_1,
                audience.clone(),
                BodyKindV1::WorldAction,
                None,
                not_before,
                expires,
                nonce + 1,
                PayloadV1::Inline(payload_2.clone()),
                vec!["act".to_owned()],
            ) else {
                return Err(TestCaseError::fail("sign conflict_env failed"));
            };
            prop_assert_eq!(
                admission.admit(&conflict_env, now, |_| false),
                Err(AdmissionError::Conflict)
            );
        }

        // Distinct envelope_id with stale nonce -> StaleNonce; higher nonce -> Fresh
        if env_id_2 != env_id_1 {
            let Ok(stale_env) = make_signed_envelope(
                &key,
                env_id_2,
                audience.clone(),
                BodyKindV1::WorldAction,
                None,
                not_before,
                expires,
                nonce,
                PayloadV1::Inline(payload_2.clone()),
                vec!["act".to_owned()],
            ) else {
                return Err(TestCaseError::fail("sign stale_env failed"));
            };
            prop_assert_eq!(
                admission.admit(&stale_env, now, |_| false),
                Err(AdmissionError::StaleNonce { nonce, last: nonce })
            );

            let Ok(next_env) = make_signed_envelope(
                &key,
                env_id_2,
                audience.clone(),
                BodyKindV1::WorldAction,
                None,
                not_before,
                expires,
                nonce + 1,
                PayloadV1::Inline(payload_2),
                vec!["act".to_owned()],
            ) else {
                return Err(TestCaseError::fail("sign next_env failed"));
            };
            prop_assert_eq!(
                admission.admit(&next_env, now, |_| false),
                Ok(Admitted::Fresh)
            );
        }

        // Zero nonce without journal_link -> UnorderedZeroNonce
        let Ok(zero_nonce_env) = make_signed_envelope(
            &key,
            [0xEE_u8; 16],
            audience,
            BodyKindV1::WorldAction,
            None,
            0,
            0,
            0,
            PayloadV1::Inline(Vec::new()),
            vec!["act".to_owned()],
        ) else {
            return Err(TestCaseError::fail("sign zero_nonce_env failed"));
        };
        prop_assert_eq!(
            admission.admit(&zero_nonce_env, now, |_| false),
            Err(AdmissionError::UnorderedZeroNonce)
        );
    }

    #[test]
    fn journal_buffer_reassembles_any_permutation_in_order(
        seed in any::<[u8; 32]>(),
        start_id in any::<[u8; 32]>(),
        audience in arb_audience(),
        perm in prop::sample::subsequence((0_usize..6_usize).collect::<Vec<_>>(), 1..=6)
            .prop_flat_map(|mut v| {
                let len = v.len();
                v.clear();
                v.extend(0..len);
                Just(v).prop_shuffle()
            }),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let count = perm.len();

        let mut chain = Vec::with_capacity(count);
        let mut prev_hash = [0_u8; 32];
        for seq_idx in 0..count {
            let Ok(seq) = u64::try_from(seq_idx) else {
                return Err(TestCaseError::fail("seq conversion"));
            };
            let mut eid = [0_u8; 16];
            eid[..8].copy_from_slice(&seq.to_le_bytes());
            let Ok(env) = make_signed_envelope(
                &key,
                eid,
                audience.clone(),
                BodyKindV1::JournalAppend,
                Some(JournalLinkV1 {
                    start_id,
                    prev_hash,
                    seq,
                }),
                0,
                0,
                0,
                PayloadV1::Inline(seq.to_le_bytes().to_vec()),
                vec!["append".to_owned()],
            ) else {
                return Err(TestCaseError::fail("sign journal entry failed"));
            };
            let Ok(h) = env.content_hash() else {
                return Err(TestCaseError::fail("content_hash failed"));
            };
            prev_hash = h;
            chain.push(env);
        }

        let mut buffer = JournalBuffer::new(count);
        let mut released = Vec::with_capacity(count);
        for &idx in &perm {
            let Ok(batch) = buffer.push(chain[idx].clone()) else {
                return Err(TestCaseError::fail("JournalBuffer::push failed"));
            };
            released.extend(batch);
        }

        prop_assert_eq!(released.len(), count);
        prop_assert_eq!(buffer.buffered_len(), 0);
        for (expected_idx, env) in released.iter().enumerate() {
            prop_assert_eq!(env, &chain[expected_idx]);
        }

        // Redelivering any released entry is a no-op.
        let Ok(redelivery) = buffer.push(chain[0].clone()) else {
            return Err(TestCaseError::fail("redelivery push failed"));
        };
        prop_assert!(redelivery.is_empty());
        prop_assert_eq!(buffer.buffered_len(), 0);

        // Zero-capacity buffer rejects future (seq >= 1) entries with Full { limit: 0 }.
        if count >= 2 {
            let mut zero_buf = JournalBuffer::new(0);
            prop_assert_eq!(
                zero_buf.push(chain[1].clone()),
                Err(JournalBufferError::Full { limit: 0 })
            );
        }
    }
}
