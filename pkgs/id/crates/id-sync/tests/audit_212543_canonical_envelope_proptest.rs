//! Property-based audit suite for `id_sync::canonical_envelope` (run 20261229-212543).
//!
//! Covers `ReplyRouteV1` canonical encoding/trailing-byte rejection, carrier
//! security-floor enforcement, `CanonicalEnvelopeV1` sign/verify/frame round-trips,
//! `CapabilityChainV1` attenuation invariants, `Admission` replay/window/revocation
//! gates, and `JournalBuffer` bounded out-of-order release.

use ed25519_dalek::SigningKey;
use id_sync::canonical_envelope::{
    Admission, AdmissionError, Admitted, AudienceV1, BodyKindV1, CapabilityChainV1,
    CanonicalEnvelopeV1, ENV_VERSION, EnvelopeError, EnvelopeFieldsV1, JournalBuffer,
    JournalBufferError, JournalLinkV1, PayloadV1, ReplyRouteV1, check_carrier_floor,
    check_reply_route_floor, open_frame,
};
use id_sync::wire_frame::{FrameKind, FrameV1, SCHEMA_MAJOR};
use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

fn signing_key(seed: u8) -> SigningKey {
    let mut bytes = [0_u8; 32];
    bytes.fill(seed.max(1));
    SigningKey::from_bytes(&bytes)
}

fn arb_audience() -> impl Strategy<Value = AudienceV1> {
    prop_oneof![
        any::<[u8; 32]>().prop_map(AudienceV1::World),
        any::<[u8; 32]>().prop_map(AudienceV1::Node),
        "[a-z0-9_-]{1,24}".prop_map(AudienceV1::GraphNamespace),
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
        prop::collection::vec(any::<u8>(), 0..=96).prop_map(PayloadV1::Inline),
        (any::<[u8; 32]>(), any::<u64>()).prop_map(|(blake3, len)| PayloadV1::BlobRef {
            blake3,
            len,
        }),
    ]
}

fn arb_sorted_scope() -> impl Strategy<Value = Vec<String>> {
    prop::collection::btree_set(r"[a-z]{2,8}\.[a-z]{2,8}", 1..=5)
        .prop_map(|set| set.into_iter().collect())
}

fn arb_registered_carrier() -> impl Strategy<Value = (&'static str, u8)> {
    prop_oneof![
        Just(("quic", 3_u8)),
        Just(("tor", 3_u8)),
        Just(("wss", 2_u8)),
        Just(("mqtt", 2_u8)),
        Just(("rest", 2_u8)),
        Just(("https-sse", 2_u8)),
        Just(("email", 1_u8)),
        Just(("idbundle", 1_u8)),
    ]
}

fn base_frame(sender: [u8; 32]) -> FrameV1 {
    FrameV1 {
        major: SCHEMA_MAJOR,
        minor: 0,
        kind: FrameKind::Direct.wire(),
        flags: 0,
        sender,
        recipient: None,
        stream_id: 0,
        sequence: 1,
        timestamp_ms: 1_700_000_000_000,
        extensions: Vec::new(),
        payload: Vec::new(),
    }
}

fn root_chain(issuer: [u8; 32], scope: Vec<String>, expires_at_ms: u64) -> CapabilityChainV1 {
    CapabilityChainV1 {
        root_issuer: issuer,
        root_scope: scope,
        root_expires_at_ms: expires_at_ms,
        links: Vec::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn reply_route_roundtrip_hash_determinism_and_trailing_byte_rejection(
        (adapter, tier) in arb_registered_carrier(),
        address in prop::collection::vec(any::<u8>(), 0..=48),
        correlation in proptest::option::of(prop::collection::vec(any::<u8>(), 0..=24)),
        extra_byte in any::<u8>(),
    ) {
        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address,
            min_security_tier: tier,
            correlation,
        };
        let Ok(encoded) = route.encode() else {
            return Err(TestCaseError::fail("ReplyRouteV1::encode failed"));
        };
        let Ok(decoded) = ReplyRouteV1::decode(&encoded) else {
            return Err(TestCaseError::fail("ReplyRouteV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &route);
        prop_assert_eq!(route.hash(), decoded.hash());
        prop_assert!(check_reply_route_floor(&route).is_ok());

        let mut with_trailing = encoded;
        with_trailing.push(extra_byte);
        let trailing_res = ReplyRouteV1::decode(&with_trailing);
        prop_assert!(matches!(trailing_res, Err(EnvelopeError::Malformed(_))));
    }

    #[test]
    fn carrier_floor_enforcement_and_encryption_elevation(
        (carrier, tier) in arb_registered_carrier(),
        required in 0_u8..=4_u8,
        encrypted in any::<bool>(),
    ) {
        let effective_expected = if encrypted { tier.max(3) } else { tier };
        let res = check_carrier_floor(carrier, required, encrypted);
        if effective_expected >= required {
            prop_assert_eq!(res, Ok(effective_expected));
        } else {
            prop_assert_eq!(
                res,
                Err(EnvelopeError::CarrierDowngrade {
                    carrier: carrier.to_owned(),
                    tier,
                    required,
                })
            );
        }
    }

    #[test]
    fn signed_envelope_frame_roundtrip_and_reply_route_binding(
        seed in 1_u8..=200,
        envelope_id in any::<[u8; 16]>(),
        audience in arb_audience(),
        body_kind in arb_body_kind(),
        payload in arb_payload(),
        scope in arb_sorted_scope(),
        (adapter, tier) in arb_registered_carrier(),
        address in prop::collection::vec(any::<u8>(), 1..=32),
        replay_nonce in 1_u64..=10_000_u64,
    ) {
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let route = ReplyRouteV1 {
            adapter: adapter.to_owned(),
            address,
            min_security_tier: tier,
            correlation: None,
        };
        let Ok(route_hash) = route.hash() else {
            return Err(TestCaseError::fail("ReplyRouteV1::hash failed"));
        };
        let fields = EnvelopeFieldsV1 {
            env_version: ENV_VERSION,
            envelope_id,
            issuer,
            audience,
            reply_route_hash: Some(route_hash),
            capability_proof: root_chain(issuer, scope, 0),
            body_kind,
            journal_link: None,
            not_before_ms: 0,
            expires_at_ms: 0,
            replay_nonce,
            payload,
        };
        let Ok(env) = fields.sign(&key) else {
            return Err(TestCaseError::fail("EnvelopeFieldsV1::sign failed"));
        };
        prop_assert!(env.verify().is_ok());

        let Ok(encoded) = env.encode() else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::encode failed"));
        };
        let Ok(decoded) = CanonicalEnvelopeV1::decode(&encoded) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::decode failed"));
        };
        prop_assert_eq!(&decoded, &env);

        let Ok(frame_bytes) = env.to_frame(base_frame(issuer), Some(&route)) else {
            return Err(TestCaseError::fail("CanonicalEnvelopeV1::to_frame failed"));
        };
        let Ok((opened_env, opened_route)) = open_frame(&frame_bytes) else {
            return Err(TestCaseError::fail("open_frame failed"));
        };
        prop_assert_eq!(&opened_env, &env);
        prop_assert_eq!(opened_route, Some(route));

        // Omitting a committed route must be refused.
        let missing_route = env.to_frame(base_frame(issuer), None);
        prop_assert!(matches!(missing_route, Err(EnvelopeError::ReplyRoute(_))));
    }

    #[test]
    fn capability_chain_delegation_attenuates_and_rejects_widening(
        root_seed in 1_u8..=100,
        delegate_seed in 101_u8..=200,
        scope in arb_sorted_scope(),
        root_exp in 1_000_u64..=100_000_u64,
    ) {
        let root_key = signing_key(root_seed);
        let delegate_key = signing_key(delegate_seed);
        let root_pub = root_key.verifying_key().to_bytes();
        let delegate_pub = delegate_key.verifying_key().to_bytes();

        let mut chain = root_chain(root_pub, scope.clone(), root_exp);
        let sub_scope = vec![scope[0].clone()];
        let Ok(()) = chain.delegate(&root_key, delegate_pub, sub_scope.clone(), root_exp) else {
            return Err(TestCaseError::fail("CapabilityChainV1::delegate failed"));
        };
        prop_assert_eq!(chain.holder(), delegate_pub);
        prop_assert_eq!(chain.effective_scope(), sub_scope.as_slice());
        prop_assert!(chain.verify().is_ok());

        // Widening scope beyond parent must fail verification.
        let mut widened = root_chain(root_pub, sub_scope, root_exp);
        let extra = vec!["zzz.widened".to_owned()];
        let Ok(()) = widened.delegate(&root_key, delegate_pub, extra, root_exp) else {
            return Err(TestCaseError::fail("delegate for widening check failed"));
        };
        prop_assert!(matches!(widened.verify(), Err(EnvelopeError::Chain(_))));
    }

    #[test]
    fn admission_replay_monotonicity_dedup_window_and_revocation(
        seed in 1_u8..=200,
        id1 in any::<[u8; 16]>(),
        id2 in any::<[u8; 16]>(),
        nonce1 in 1_u64..=1_000_u64,
        delta in 1_u64..=500_u64,
        not_before in 100_u64..=500_u64,
        ttl in 100_u64..=500_u64,
    ) {
        prop_assume!(id1 != id2);
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let expires = not_before.saturating_add(ttl);
        let now = not_before;

        let make_env = |envelope_id: [u8; 16], replay_nonce: u64, payload_byte: u8| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id,
                issuer,
                audience: AudienceV1::GraphNamespace("audit-ns".to_owned()),
                reply_route_hash: None,
                capability_proof: root_chain(issuer, vec!["sync.write".to_owned()], 0),
                body_kind: BodyKindV1::WorldAction,
                journal_link: None,
                not_before_ms: not_before,
                expires_at_ms: expires,
                replay_nonce,
                payload: PayloadV1::Inline(vec![payload_byte]),
            }
            .sign(&key)
        };

        let Ok(env1) = make_env(id1, nonce1, 1) else {
            return Err(TestCaseError::fail("sign env1 failed"));
        };
        let Ok(env2) = make_env(id2, nonce1.saturating_add(delta), 2) else {
            return Err(TestCaseError::fail("sign env2 failed"));
        };

        let mut adm = Admission::new();
        // Before validity window -> NotYetValid.
        prop_assert_eq!(
            adm.admit(&env1, not_before.saturating_sub(1), |_| false),
            Err(AdmissionError::NotYetValid(not_before))
        );
        // After expiry -> Expired.
        prop_assert_eq!(
            adm.admit(&env1, expires.saturating_add(1), |_| false),
            Err(AdmissionError::Expired(expires))
        );
        // Revoked capability -> Revoked.
        prop_assert!(matches!(
            adm.admit(&env1, now, |_| true),
            Err(AdmissionError::Revoked(_))
        ));
        // Fresh admission succeeds; exact redelivery returns Duplicate.
        prop_assert_eq!(adm.admit(&env1, now, |_| false), Ok(Admitted::Fresh));
        prop_assert_eq!(adm.admit(&env1, now, |_| false), Ok(Admitted::Duplicate));
        // Higher nonce succeeds; stale nonce refused.
        prop_assert_eq!(adm.admit(&env2, now, |_| false), Ok(Admitted::Fresh));
        let Ok(stale) = make_env([0xFF; 16], nonce1, 3) else {
            return Err(TestCaseError::fail("sign stale failed"));
        };
        prop_assert!(matches!(
            adm.admit(&stale, now, |_| false),
            Err(AdmissionError::StaleNonce { .. })
        ), "expected StaleNonce");
    }

    #[test]
    fn journal_buffer_orders_out_of_order_pair_and_enforces_limit(
        seed in 1_u8..=200,
        start_id in any::<[u8; 32]>(),
        id0 in any::<[u8; 16]>(),
        id1 in any::<[u8; 16]>(),
        b0 in any::<u8>(),
        b1 in any::<u8>(),
    ) {
        prop_assume!(id0 != id1);
        let key = signing_key(seed);
        let issuer = key.verifying_key().to_bytes();
        let make_entry = |envelope_id: [u8; 16], prev_hash: [u8; 32], seq: u64, byte: u8| {
            EnvelopeFieldsV1 {
                env_version: ENV_VERSION,
                envelope_id,
                issuer,
                audience: AudienceV1::World(start_id),
                reply_route_hash: None,
                capability_proof: root_chain(issuer, vec!["journal.append".to_owned()], 0),
                body_kind: BodyKindV1::JournalAppend,
                journal_link: Some(JournalLinkV1 {
                    start_id,
                    prev_hash,
                    seq,
                }),
                not_before_ms: 0,
                expires_at_ms: 0,
                replay_nonce: 0,
                payload: PayloadV1::Inline(vec![byte]),
            }
            .sign(&key)
        };

        let Ok(e0) = make_entry(id0, [0_u8; 32], 0, b0) else {
            return Err(TestCaseError::fail("sign e0 failed"));
        };
        let Ok(h0) = e0.content_hash() else {
            return Err(TestCaseError::fail("content_hash e0 failed"));
        };
        let Ok(e1) = make_entry(id1, h0, 1, b1) else {
            return Err(TestCaseError::fail("sign e1 failed"));
        };

        // Limit 0 rejects buffering an out-of-order entry.
        let mut zero_buf = JournalBuffer::new(0);
        prop_assert_eq!(
            zero_buf.push(e1.clone()),
            Err(JournalBufferError::Full { limit: 0 })
        );

        // Limit 1 buffers seq 1, ignores duplicate seq 1, then releases [e0, e1] on seq 0.
        let mut buf = JournalBuffer::new(1);
        prop_assert_eq!(buf.push(e1.clone()), Ok(Vec::new()));
        prop_assert_eq!(buf.buffered_len(), 1);
        prop_assert_eq!(buf.push(e1.clone()), Ok(Vec::new()));
        prop_assert_eq!(buf.buffered_len(), 1);

        let Ok(released) = buf.push(e0.clone()) else {
            return Err(TestCaseError::fail("JournalBuffer::push e0 failed"));
        };
        prop_assert_eq!(released, vec![e0, e1]);
        prop_assert_eq!(buf.buffered_len(), 0);
    }
}

#[test]
fn unknown_carrier_is_refused() {
    let err = check_carrier_floor("carrier-does-not-exist", 0, false);
    assert_eq!(
        err,
        Err(EnvelopeError::UnknownCarrier(
            "carrier-does-not-exist".to_owned()
        ))
    );
}
