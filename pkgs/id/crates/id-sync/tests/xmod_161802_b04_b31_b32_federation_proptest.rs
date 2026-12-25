//! Cross-module property-based tests for federation slices
//! `b04_signature_suites`, `b31_peer_classes`, and `b32_ingest_gate`
//! (Run 20261224-161802).
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    KNOWN_SUITES, SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, known_suite,
    signing_preimage,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn build_signed_b04_envelope(
    sk: &SigningKey,
    suite: u64,
    key_id: &str,
    scope: &str,
    event_id: &[u8],
    object_id: &[u8],
    digest: &[u8],
    payload_len: u64,
    issued_at: u64,
) -> Vec<u8> {
    let mut body_entries = vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
    ];
    let body_bytes = encode_canonical(&Value::Map(body_entries.clone())).expect("canonical body");
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage).to_bytes();
    body_entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    encode_canonical(&Value::Map(body_entries)).expect("canonical envelope")
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn b04_suite_registry_verifies_canonical_cbor_and_fails_closed(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        object_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..96),
        issued_at in 1u64..1_000_000,
        unknown_suite in 2u16..500,
        key_id in "[a-z][a-z0-9_-]{1,12}",
        scope in "[a-z][a-z0-9/_-]{1,16}",
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let digest = payload_digest(&payload);

        prop_assert!(!KNOWN_SUITES.is_empty());
        prop_assert!(known_suite(SUITE_ED25519_DET_CBOR_V1).is_some());
        prop_assert!(known_suite(unknown_suite).is_none());

        let v1 = SuiteRegistry::v1();
        prop_assert!(v1.allows(SUITE_ED25519_DET_CBOR_V1));
        prop_assert!(!v1.is_empty());
        prop_assert_eq!(v1.len(), 1);

        let envelope = build_signed_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &key_id,
            &scope,
            &event_id,
            &object_id,
            &digest,
            payload.len() as u64,
            issued_at,
        );

        let verified = v1.verify(&envelope, &vk).expect("v1 envelope should verify");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, key_id);
        prop_assert_eq!(verified.scope, scope);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_len, payload.len() as u64);

        // Fail closed when allowlist retires v1.
        let empty_registry = SuiteRegistry::with_allowlist(&[]);
        prop_assert!(empty_registry.is_empty());
        prop_assert_eq!(
            empty_registry.verify(&envelope, &vk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed before signature work.
        let unknown_env = build_signed_b04_envelope(
            &sk,
            u64::from(unknown_suite),
            "k1",
            "s1",
            &event_id,
            &object_id,
            &digest,
            payload.len() as u64,
            issued_at,
        );
        prop_assert_eq!(
            v1.verify(&unknown_env, &vk),
            Err(SuiteError::UnknownSuite(u64::from(unknown_suite)))
        );

        // Wrong verifying key fails with InvalidSignature.
        let mut alt_seed = seed;
        alt_seed[0] ^= 0xFF;
        let alt_vk = SigningKey::from_bytes(&alt_seed).verifying_key().to_bytes();
        prop_assert_eq!(v1.verify(&envelope, &alt_vk), Err(SuiteError::InvalidSignature));
    }

    #[test]
    fn b31_peer_class_matrix_enforces_direction_gate_and_non_escalation(
        class in arb_peer_class(),
        op in arb_operation(),
        dir in arb_direction(),
        relay_granted in any::<bool>(),
        sig_ok in any::<bool>(),
        auth_ok in any::<bool>(),
        sem_ok in any::<bool>(),
        scope_ok in any::<bool>(),
        valid_from in 100u64..1_000,
        duration in 1u64..1_000,
        now in 0u64..2_500,
    ) {
        let gate = GateEvidence {
            signature_valid: sig_ok,
            signer_authorized: auth_ok,
            semantically_valid: sem_ok,
            scope_authorized: scope_ok,
        };
        let all_ops = BTreeSet::from([
            Operation::AcceptData,
            Operation::SendData,
            Operation::QueryRelay,
            Operation::CompletenessAuthority,
            Operation::CrossTenantAccess,
        ]);
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class,
            operations: all_ops,
            relay_granted,
            scope: "world/main".to_owned(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(valid_from + duration),
        };

        let decision = decide(Some(&policy), op, dir, &gate, now);

        // No class ever grants CompletenessAuthority or CrossTenantAccess.
        if matches!(op, Operation::CompletenessAuthority | Operation::CrossTenantAccess) {
            prop_assert!(matches!(decision, Decision::Deny(_)));
        }

        // Direction mismatch always denies.
        if dir != op.direction() {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // Unknown peer or out-of-window policy always denies.
        if class == PeerClass::Unknown || !policy.in_force_at(now) {
            prop_assert!(matches!(decision, Decision::Deny(_)));
            return Ok(());
        }

        // Inbound AcceptData requires all gate checks, even for FullyTrusted.
        if op == Operation::AcceptData {
            let class_allows = matches!(class, PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom);
            if class_allows && gate.signature_valid && gate.signer_authorized && gate.semantically_valid && gate.scope_authorized {
                prop_assert_eq!(decision, Decision::Allow);
            } else {
                prop_assert!(matches!(decision, Decision::Deny(_)));
            }
        }

        // QueryRelay requires explicit relay_granted and outbound-capable class.
        if op == Operation::QueryRelay {
            let class_allows = matches!(class, PeerClass::FullyTrusted | PeerClass::SendOnly);
            if class_allows && relay_granted {
                prop_assert_eq!(decision, Decision::Allow);
            } else {
                prop_assert!(matches!(decision, Decision::Deny(_)));
            }
        }

        // Missing policy (None) always denies when direction matches.
        prop_assert!(matches!(decide(None, op, op.direction(), &GateEvidence::all_pass(), now), Decision::Deny(_)));
    }

    #[test]
    fn b32_ingest_gate_uniform_across_paths_and_couples_with_b31(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..100_000,
        max_age in 10u64..500,
        max_future_skew in 10u64..500,
        path_idx in 0usize..5,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let scope = "world/sync";
        let signer = "node-alpha";
        let auth = SignerAuthorization {
            identity: signer.to_owned(),
            verifying_key: vk,
            scopes: BTreeSet::from([scope.to_owned()]),
        };
        let window = FreshnessWindow { max_age, max_future_skew };
        let path = IngressPath::ALL[path_idx];

        let mut gate = IngestGate::new(vec![auth], window);
        let mut env = sign_envelope(&sk, signer, scope, &payload, event_id, issued_at);

        // Tampered signature must fail before admission on every path without mutating state.
        let orig_sig = env.signature;
        env.signature = None;
        prop_assert_eq!(gate.admit(path, &env, issued_at), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        env.signature = orig_sig;

        // Stale timestamp fails closed without mutating state.
        let stale_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert!(!window.is_within(issued_at, stale_now));
        prop_assert_eq!(gate.admit(path, &env, stale_now), Err(RejectReason::Stale));
        prop_assert_eq!(gate.admitted_count(), 0);

        // Fresh admission succeeds identically on all ingress paths.
        prop_assert!(window.is_within(issued_at, issued_at));
        let admitted = gate.admit(path, &env, issued_at);
        prop_assert!(admitted.is_ok());
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));

        // Coupled B31 decision allows AcceptData for AcceptSignedFrom once B32 admitted.
        let policy = PeerPolicy {
            peer_id: signer.to_owned(),
            class: PeerClass::AcceptSignedFrom,
            operations: BTreeSet::from([Operation::AcceptData]),
            relay_granted: false,
            scope: scope.to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        prop_assert_eq!(
            decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), issued_at),
            Decision::Allow
        );

        // Replaying the same event_id on any path is rejected as Replay.
        let replay_path = IngressPath::ALL[(path_idx + 1) % IngressPath::ALL.len()];
        prop_assert_eq!(gate.admit(replay_path, &env, issued_at), Err(RejectReason::Replay));
        prop_assert_eq!(gate.admitted_count(), 1);
    }
}
