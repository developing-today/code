//! Cross-module property-based tests for federation slices
//! `b04_signature_suites`, `b05_signer_binding`, and `b06_rejection_events`
//! (Run 32, 20261223-121640).
//!
//! Covers:
//! - B04 `SuiteRegistry` canonical-CBOR Ed25519 verification round-trip,
//!   fail-closed allowlist (`DisallowedSuite`, `UnknownSuite`), and signature tampering.
//! - B05 `BindingRegistry` idempotent binding, cross-identity key-reuse rejection,
//!   `retire_identity`, and identity-first rejection in `verify_bound_signature`.
//! - B05 `legacy_preimage_v1` byte determinism and `after` omission contract.
//! - B06 `ObservedGate` lockstep equivalence with bare `IngestGate`, `policy_digest`
//!   permutation invariance, `RejectionLog::counts` / `Visibility::LocalOnly`, and
//!   `verify_chain` tamper detection (`ChainError::Sequence`, `ChainError::Link`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b06_rejection_events::{
    ChainError, ObservedGate, REASON_CLASSES, Visibility, policy_digest, verify_chain,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn build_signed_b04_envelope(
    signing_key: &SigningKey,
    suite_id: u64,
    key_id: &str,
    scope: &str,
    issued_at: u64,
    payload_len: u64,
    event_id: &[u8],
) -> Vec<u8> {
    let body_entries = vec![
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text(key_id.to_owned()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(vec![0xAA; 16]),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(vec![0xBB; 32]),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite_id)),
    ];
    let body = Value::Map(body_entries.clone());
    let body_bytes = encode_canonical(&body).expect("canonical body");
    let preimage = signing_preimage(&body_bytes);
    let sig = signing_key.sign(&preimage).to_bytes();

    let mut full_entries = body_entries;
    full_entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    encode_canonical(&Value::Map(full_entries)).expect("canonical envelope")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_b04_suite_registry_verify_and_fail_closed_allowlist(
        key_seed in any::<[u8; 32]>(),
        event_id in prop::collection::vec(any::<u8>(), 1..32),
        issued_at in any::<u64>(),
        payload_len in any::<u64>(),
        unknown_suite in 2u16..u16::MAX,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let pk = sk.verifying_key().to_bytes();

        let valid_bytes = build_signed_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-1",
            "world:sync",
            issued_at,
            payload_len,
            &event_id,
        );

        let v1 = SuiteRegistry::v1();
        let verified = v1.verify(&valid_bytes, &pk).expect("v1 verifies valid envelope");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "key-1");
        prop_assert_eq!(verified.scope, "world:sync");
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.event_id, event_id);

        // Empty allowlist must fail closed with DisallowedSuite before crypto.
        let empty = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty.verify(&valid_bytes, &pk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite fails closed with UnknownSuite.
        let unknown_bytes = build_signed_b04_envelope(
            &sk,
            u64::from(unknown_suite),
            "key-1",
            "world:sync",
            issued_at,
            payload_len,
            &[1, 2, 3],
        );
        prop_assert_eq!(
            v1.verify(&unknown_bytes, &pk),
            Err(SuiteError::UnknownSuite(u64::from(unknown_suite)))
        );

        // Tampering with signature fails with InvalidSignature.
        let mut wrong_pk = pk;
        wrong_pk[0] ^= 0x01;
        let res = v1.verify(&valid_bytes, &wrong_pk);
        prop_assert!(matches!(res, Err(SuiteError::InvalidSignature | SuiteError::BadKey)));
    }

    #[test]
    fn prop_b05_binding_registry_identity_first_rejection(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        msg in prop::collection::vec(any::<u8>(), 0..128),
    ) {
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let pk_b = sk_b.verifying_key().to_bytes();
        prop_assume!(pk_a != pk_b);

        let sig_a = sk_a.sign(&msg).to_bytes();
        let sig_b = sk_b.sign(&msg).to_bytes();

        // Presence check succeeds for both keys even with an empty registry.
        prop_assert!(verify_signature_presence(&pk_a, &msg, &sig_a).is_ok());
        prop_assert!(verify_signature_presence(&pk_b, &msg, &sig_b).is_ok());

        let mut reg = BindingRegistry::new();
        // Unbound key fails with UnboundKey even when signature is valid.
        prop_assert!(matches!(
            verify_bound_signature(&reg, "alice", &pk_a, &msg, &sig_a),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");

        // Bind alice -> pk_a; re-bind is idempotent; binding pk_a to bob fails.
        prop_assert!(reg.bind("alice", pk_a).is_ok());
        prop_assert!(reg.bind("alice", pk_a).is_ok());
        prop_assert!(matches!(
            reg.bind("bob", pk_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        // Bound verification succeeds for alice and fails with IdentityMismatch for bob.
        let ok = verify_bound_signature(&reg, "alice", &pk_a, &msg, &sig_a).unwrap();
        prop_assert_eq!(ok.identity, "alice");
        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &pk_a, &msg, &sig_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected Err(IdentityMismatch)");

        // Retire removes alice's binding and subsequent verification fails closed.
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert_eq!(reg.retire_identity("alice"), 0);
        prop_assert!(matches!(
            verify_bound_signature(&reg, "alice", &pk_a, &msg, &sig_a),
            Err(BindingError::UnboundKey { .. })
        ), "expected Err(UnboundKey)");
    }

    #[test]
    fn prop_b05_legacy_preimage_v1_determinism_and_after_omission(
        seq in 1u64..10_000u64,
        after in prop::collection::vec("[a-f0-9]{4,8}", 0..4),
    ) {
        let body_val = serde_json::json!({"k": "v"});
        let legacy = LegacyBodyV1 {
            author: "deadbeef",
            seq,
            prev: "",
            kind: "document",
            body: &body_val,
            after: &after,
        };
        let b1 = legacy_preimage_v1(&legacy).unwrap();
        let b2 = legacy_preimage_v1(&legacy).unwrap();
        prop_assert_eq!(b1.clone(), b2);

        let text = String::from_utf8(b1).unwrap();
        if after.is_empty() {
            prop_assert!(!text.contains("\"after\""));
        } else {
            prop_assert!(text.contains("\"after\""));
        }
    }

    #[test]
    fn prop_b06_observed_gate_lockstep_and_chain_tamper_detection(
        ops in prop::collection::vec((0u8..7, 0usize..5, any::<[u8; 16]>()), 1..24),
    ) {
        let sk_alice = SigningKey::from_bytes(&[71u8; 32]);
        let sk_bob = SigningKey::from_bytes(&[72u8; 32]);
        let sk_rogue = SigningKey::from_bytes(&[73u8; 32]);

        let auth_alice = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: sk_alice.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync".to_owned()]),
        };
        let auth_bob = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: sk_bob.verifying_key().to_bytes(),
            scopes: BTreeSet::from(["sync".to_owned()]),
        };
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };

        // Policy digest must be invariant to signer ordering.
        let d1 = policy_digest(&[auth_alice.clone(), auth_bob.clone()], freshness);
        let d2 = policy_digest(&[auth_bob.clone(), auth_alice.clone()], freshness);
        prop_assert_eq!(d1, d2);

        let mut observed = ObservedGate::new(vec![auth_alice.clone(), auth_bob.clone()], freshness);
        let mut bare = IngestGate::new(vec![auth_alice, auth_bob], freshness);

        let now = 1_000u64;
        let mut expected_refusals = 0usize;

        for (kind, path_idx, eid_half) in ops {
            let mut event_id = [0u8; 32];
            event_id[..16].copy_from_slice(&eid_half);
            let path = IngressPath::ALL[path_idx % IngressPath::ALL.len()];

            let env = match kind {
                0 => sign_envelope(&sk_alice, "alice", "sync", b"ok", event_id, now),
                1 => {
                    let mut e = sign_envelope(&sk_alice, "alice", "sync", b"unsigned", event_id, now);
                    e.signature = None;
                    e
                }
                2 => sign_envelope(&sk_rogue, "rogue", "sync", b"unknown", event_id, now),
                3 => sign_envelope(&sk_alice, "bob", "sync", b"mismatch", event_id, now),
                4 => sign_envelope(&sk_alice, "alice", "admin", b"unauth", event_id, now),
                5 => sign_envelope(&sk_alice, "alice", "sync", b"stale", event_id, now - 200),
                _ => sign_envelope(&sk_alice, "alice", "sync", b"future", event_id, now + 50),
            };

            let r_obs = observed.admit(path, &env, now);
            let r_bare = bare.admit(path, &env, now);
            prop_assert_eq!(r_obs.clone(), r_bare);
            if r_obs.is_err() {
                expected_refusals += 1;
            }
        }

        let log = observed.log();
        prop_assert_eq!(log.len(), expected_refusals);
        prop_assert!(log.verify_chain().is_ok());

        let counts = log.counts();
        prop_assert_eq!(counts.len(), REASON_CLASSES.len());
        let sum_counts: u64 = counts.values().sum();
        prop_assert_eq!(sum_counts, expected_refusals as u64);

        for ev in log.events() {
            prop_assert_eq!(ev.visibility, Visibility::LocalOnly);
            prop_assert_eq!(ev.policy_digest, d1);
        }

        if !log.is_empty() {
            let mut bad_seq = log.events().to_vec();
            bad_seq[0].sequence = 99;
            prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(0)));

            let mut bad_link = log.events().to_vec();
            bad_link[0].prev[0] ^= 0xFF;
            prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(0)));
        }
    }
}
