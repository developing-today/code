//! Cross-module property-based invariants across federation slices
//! `b04_signature_suites`, `b15_peer_priority`, `b18_query_privacy`,
//! `b20_request_identity`, and `b31_peer_classes` (Run 12).
//!
//! Verifies:
//! 1. `b04_signature_suites::SuiteRegistry` allowlist enforcement, unknown/
//!    retired suite fail-closed rejection, signature length checks, and
//!    single-bit tamper rejection over canonical CBOR envelopes.
//! 2. `b15_peer_priority::plan` determinism, duplicate entry skipping,
//!    B31 trust-class/validity/disabled gating, and `RoutingAdvice` demotion
//!    without adding or removing eligible peers.
//! 3. `b18_query_privacy::PrivacyPolicy` truthfulness, `release` expiry and
//!    retention ceiling capping, and `Gate` fail-closed send enforcement.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b15_peer_priority::{
    RemoteEntry, RoutingAdvice, SkipReason, plan,
};
use id_sync::federation::slices::b18_query_privacy::{
    Decision, Disclose, Field, Gate, GateError, MAX_RETENTION_SECS, PolicyError, PrivacyPolicy,
    Query, ReleaseError, ScopePolicy, Withheld, release,
};
use id_sync::federation::slices::b20_request_identity::{QueryBinding, RequestId};
use id_sync::federation::slices::b31_peer_classes::{Operation, PeerClass, PeerPolicy};
use proptest::prelude::*;

fn build_b04_body(
    suite: u64,
    key_id: &str,
    scope: &str,
    issued_at: u64,
    payload_len: u64,
) -> Value {
    Value::Map(vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(vec![1u8; 32]),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(vec![2u8; 32]),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(vec![3u8; 32]),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
    ])
}

fn sign_b04_envelope(body: &Value, key: &SigningKey, sig_override: Option<Vec<u8>>) -> Vec<u8> {
    let body_bytes = encode_canonical(body).unwrap();
    let sig = sig_override.unwrap_or_else(|| {
        key.sign(&signing_preimage(&body_bytes))
            .to_bytes()
            .to_vec()
    });
    let Value::Map(mut entries) = body.clone() else {
        panic!("body must be a CBOR map");
    };
    entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(entries)).unwrap()
}

fn make_peer_policy(peer_id: &str, class: PeerClass, valid_from: u64, expires_at: u64) -> PeerPolicy {
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
        relay_granted: false,
        scope: "default".to_owned(),
        policy_version: 1,
        valid_from: Some(valid_from),
        expires_at: Some(expires_at),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_b04_suite_registry_allowlist_and_tamper_rejection(
        seed in any::<[u8; 32]>(),
        key_id in "[a-z0-9_-]{1,16}",
        scope in "[a-z/]{1,16}",
        issued_at in 1u64..2_000_000_000,
        payload_len in 0u64..100_000,
        unknown_suite in 2u64..1000,
        bad_sig_len in (0usize..128).prop_filter("non-64 len", |l| *l != 64),
    ) {
        let key = SigningKey::from_bytes(&seed);
        let vk = key.verifying_key().to_bytes();

        let body = build_b04_body(
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &scope,
            issued_at,
            payload_len,
        );
        let env = sign_b04_envelope(&body, &key, None);

        // Allowed under v1 registry.
        let v1 = SuiteRegistry::v1();
        let verified = v1.verify(&env, &vk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id.clone());
        prop_assert_eq!(verified.scope, scope.clone());
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_len, payload_len);

        // Retiring suite 1 fails closed with DisallowedSuite.
        let retired = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            retired.verify(&env, &vk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed with UnknownSuite.
        let unknown_body = build_b04_body(unknown_suite, &key_id, &scope, issued_at, payload_len);
        let unknown_env = sign_b04_envelope(&unknown_body, &key, None);
        prop_assert_eq!(
            v1.verify(&unknown_env, &vk),
            Err(SuiteError::UnknownSuite(unknown_suite))
        );

        // Bad signature length fails with BadSignatureLength.
        let bad_len_env = sign_b04_envelope(&body, &key, Some(vec![0u8; bad_sig_len]));
        prop_assert_eq!(
            v1.verify(&bad_len_env, &vk),
            Err(SuiteError::BadSignatureLength(bad_sig_len))
        );

        // Tampered signature fails with InvalidSignature.
        let body_bytes = encode_canonical(&body).unwrap();
        let mut flipped_sig = key.sign(&signing_preimage(&body_bytes)).to_bytes().to_vec();
        flipped_sig[0] ^= 0x01;
        let bad_sig_env = sign_b04_envelope(&body, &key, Some(flipped_sig));
        prop_assert_eq!(v1.verify(&bad_sig_env, &vk), Err(SuiteError::InvalidSignature));
    }

    #[test]
    fn prop_b15_plan_priority_determinism_gating_and_advice(
        p0 in 0u32..50,
        p1 in 0u32..50,
        p2 in 0u32..50,
        now in 100u64..200,
        demote_p0 in any::<bool>(),
    ) {
        let req_id = RequestId([0x42; 32]);
        let remotes = vec![
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: p0 },
            RemoteEntry { peer_id: "peer-b".to_owned(), priority: p1 },
            RemoteEntry { peer_id: "peer-c".to_owned(), priority: p2 },
            RemoteEntry { peer_id: "peer-a".to_owned(), priority: 0 }, // duplicate
            RemoteEntry { peer_id: "peer-nopolicy".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-expired".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-sendonly".to_owned(), priority: 0 },
            RemoteEntry { peer_id: "peer-disabled".to_owned(), priority: 0 },
        ];

        let mut policies = BTreeMap::new();
        policies.insert("peer-a".to_owned(), make_peer_policy("peer-a", PeerClass::FullyTrusted, 50, 300));
        policies.insert("peer-b".to_owned(), make_peer_policy("peer-b", PeerClass::AcceptSignedFrom, 50, 300));
        policies.insert("peer-c".to_owned(), make_peer_policy("peer-c", PeerClass::FullyTrusted, 50, 300));
        policies.insert("peer-expired".to_owned(), make_peer_policy("peer-expired", PeerClass::FullyTrusted, 10, 50));
        policies.insert("peer-sendonly".to_owned(), make_peer_policy("peer-sendonly", PeerClass::SendOnly, 50, 300));
        policies.insert("peer-disabled".to_owned(), make_peer_policy("peer-disabled", PeerClass::FullyTrusted, 50, 300));

        let disabled = BTreeSet::from(["peer-disabled".to_owned()]);

        let base_plan = plan(req_id, &remotes, &policies, &disabled, None, now);
        let repeat_plan = plan(req_id, &remotes, &policies, &disabled, None, now);
        prop_assert_eq!(base_plan.clone(), repeat_plan);

        // Exactly the 3 eligible peers appear in order.
        let base_set: BTreeSet<_> = base_plan.order.iter().cloned().collect();
        prop_assert_eq!(
            base_set.clone(),
            BTreeSet::from(["peer-a".to_owned(), "peer-b".to_owned(), "peer-c".to_owned()])
        );
        prop_assert_eq!(
            base_plan.skipped,
            vec![
                ("peer-a".to_owned(), SkipReason::DuplicateEntry),
                ("peer-nopolicy".to_owned(), SkipReason::NoPolicy),
                ("peer-expired".to_owned(), SkipReason::PolicyNotInForce),
                ("peer-sendonly".to_owned(), SkipReason::ClassForbidsQuery),
                ("peer-disabled".to_owned(), SkipReason::Disabled),
            ]
        );

        // RoutingAdvice never adds or removes peers; demoting peer-a places it last.
        let mut advice = RoutingAdvice::default();
        if demote_p0 {
            advice.down.insert("peer-a".to_owned());
        }
        let advised = plan(req_id, &remotes, &policies, &disabled, Some(&advice), now);
        let advised_set: BTreeSet<_> = advised.order.iter().cloned().collect();
        prop_assert_eq!(advised_set, base_set);
        if demote_p0 {
            prop_assert_eq!(advised.order.last().map(String::as_str), Some("peer-a"));
        } else {
            prop_assert_eq!(advised.order, base_plan.order);
        }
    }

    #[test]
    fn prop_b18_privacy_policy_release_and_gate_fail_closed(
        origin in any::<[u8; 32]>(),
        nonce in any::<[u8; 32]>(),
        peer_ok in any::<[u8; 32]>(),
        mut peer_denied in any::<[u8; 32]>(),
        retention_secs in 1u64..=MAX_RETENTION_SECS,
        now in 1_000u64..100_000,
        ttl in 1u64..50_000,
    ) {
        if peer_denied == peer_ok {
            peer_denied[0] ^= 0x01;
        }
        let scope = b"scope/r12".to_vec();
        let expires_at = now + ttl;

        // Invalid policy: Mitigated while disclosing all fields must fail.
        let bad_scopes = BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: Field::ALL.into_iter().collect(),
                retention_secs,
                relay: false,
                decision: Decision::Mitigated,
            }),
        )]);
        prop_assert!(matches!(
            PrivacyPolicy::new(bad_scopes),
            Err(PolicyError::DecisionMismatch { .. })
        ), "expected Err(DecisionMismatch)");

        // Valid mitigated policy withholding Origin (relay = false).
        let fields = BTreeSet::from([Field::Terms, Field::Scope, Field::Limit, Field::Deadline]);
        let policy = PrivacyPolicy::new(BTreeMap::from([(
            scope.clone(),
            ScopePolicy::Disclose(Disclose {
                recipients: BTreeSet::from([peer_ok]),
                fields: fields.clone(),
                retention_secs,
                relay: false,
                decision: Decision::Mitigated,
            }),
        )]))
        .unwrap();

        let binding = QueryBinding {
            query_digest: [0x11; 32],
            scope: scope.clone(),
            issued_at: now,
            expires_at,
            initial_max_hops: 1,
        };
        let req_id = RequestId::derive(&origin, &nonce, &binding);
        let query = Query {
            request_id: req_id,
            origin,
            scope,
            terms: b"hello".to_vec(),
            limit: Some(10),
            expires_at,
        };

        // At or after expires_at, release fails closed with Expired.
        prop_assert_eq!(
            release(&policy, &query, &[peer_ok, peer_denied], expires_at),
            Err(ReleaseError::Expired)
        );

        // Before expiry, only peer_ok is released, peer_denied is NotAuthorized,
        // and retain_until is capped at expires_at.
        let rel = release(&policy, &query, &[peer_ok, peer_denied, peer_ok], now).unwrap();
        prop_assert_eq!(rel.recipients(), BTreeSet::from([peer_ok]));
        prop_assert_eq!(rel.withheld.get(&peer_denied), Some(&Withheld::NotAuthorized));
        let disc = rel.sends.get(&peer_ok).unwrap();
        prop_assert_eq!(disc.fields(), fields);
        prop_assert!(disc.retain_until <= expires_at);
        prop_assert!(disc.origin.is_none());

        // Gate enforces exact disclosure, recipient authorization, and expiry.
        let mut gate = Gate::new();
        gate.admit(&rel);
        prop_assert_eq!(gate.send(peer_denied, disc, now), Err(GateError::NotReleased));
        prop_assert_eq!(gate.send(peer_ok, disc, expires_at), Err(GateError::Expired));

        let mut tampered = disc.clone();
        tampered.terms.push(b'!');
        prop_assert_eq!(gate.send(peer_ok, &tampered, now), Err(GateError::Mismatch));

        prop_assert_eq!(gate.send(peer_ok, disc, now), Ok(()));
        prop_assert_eq!(gate.sent().len(), 1);
    }
}
