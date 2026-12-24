//! Cross-module property-based tests for `id-sync` federation slices
//! B04 (`b04_signature_suites`), B05 (`b05_signer_binding`), and
//! B08 (`b08_sync_scope`).
//!
//! Run `20261222-232757` (Rank 3 seeded slice).

use std::collections::BTreeSet;

use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, key_fingerprint, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b08_sync_scope::{
    Exclusion, ObjectKind, ScopedRecord, SyncScopeConfig, exclusion, plan_exchange, within_capacity,
};
use id_sync::federation::slices::b31_peer_classes::{
    GateEvidence, Operation, PeerClass, PeerPolicy,
};
use proptest::prelude::*;

fn build_signed_cbor_envelope(
    sk: &SigningKey,
    suite_id: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
) -> Result<Vec<u8>, id_core::canonical_cbor::CborError> {
    let mut entries = vec![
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
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest.to_vec()),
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
    let body_bytes = encode_canonical(&Value::Map(entries.clone()))?;
    let preimage = signing_preimage(&body_bytes);
    let sig = sk.sign(&preimage).to_bytes();
    entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_vec()),
    ));
    encode_canonical(&Value::Map(entries))
}

fn full_policy(scope: &str) -> PeerPolicy {
    let mut ops = BTreeSet::new();
    ops.insert(Operation::AcceptData);
    ops.insert(Operation::SendData);
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class: PeerClass::FullyTrusted,
        operations: ops,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// B04: Valid canonical CBOR envelopes verify under `SuiteRegistry::v1()`,
    /// disallowing the suite fails closed with `DisallowedSuite`, unknown
    /// suite ids fail with `UnknownSuite`, and wrong keys fail with `InvalidSignature`.
    #[test]
    fn prop_b04_suite_registry_verify_and_fail_closed(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        event_id in prop::collection::vec(any::<u8>(), 4..32),
        object_id in prop::collection::vec(any::<u8>(), 4..32),
        payload_digest in prop::collection::vec(any::<u8>(), 32..=32),
        payload_len in 1u64..100_000,
        issued_at in 1u64..1_000_000,
        bad_suite in 2u64..1_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let pk_b = sk_b.verifying_key().to_bytes();

        let env_bytes = match build_signed_cbor_envelope(
            &sk_a,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-a",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope/main",
        ) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("cbor encode failed: {err:?}"))),
        };

        let reg = SuiteRegistry::v1();
        let verified = match reg.verify(&env_bytes, &pk_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("verify failed: {err:?}"))),
        };
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "key-a");
        prop_assert_eq!(verified.event_id, event_id.clone());
        prop_assert_eq!(verified.object_id, object_id.clone());
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, "scope/main");

        // Wrong verifying key fails with InvalidSignature.
        prop_assert_eq!(reg.verify(&env_bytes, &pk_b), Err(SuiteError::InvalidSignature));

        // Empty allowlist fails with DisallowedSuite before crypto.
        let empty_reg = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            empty_reg.verify(&env_bytes, &pk_a),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // Unknown suite id fails with UnknownSuite.
        let bad_suite_bytes = match build_signed_cbor_envelope(
            &sk_a,
            bad_suite,
            "key-a",
            &event_id,
            &object_id,
            &payload_digest,
            payload_len,
            issued_at,
            "scope/main",
        ) {
            Ok(b) => b,
            Err(err) => return Err(TestCaseError::fail(format!("cbor bad suite failed: {err:?}"))),
        };
        prop_assert_eq!(
            reg.verify(&bad_suite_bytes, &pk_a),
            Err(SuiteError::UnknownSuite(bad_suite))
        );
    }

    /// B05: `verify_bound_signature` binds identity to key (rejecting unbound
    /// keys and impersonation even when `verify_signature_presence` passes),
    /// and `retire_identity` revokes prior bindings.
    #[test]
    fn prop_b05_binding_registry_impersonation_and_retirement(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        preimage in prop::collection::vec(any::<u8>(), 1..128),
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let pk_a = sk_a.verifying_key().to_bytes();
        let sig_a = sk_a.sign(&preimage).to_bytes();

        let sk_b = SigningKey::from_bytes(&seed_b);
        let pk_b = sk_b.verifying_key().to_bytes();
        let sig_b = sk_b.sign(&preimage).to_bytes();

        let mut reg = BindingRegistry::new();
        prop_assert!(reg.bind("alice", pk_a).is_ok());

        // Bound identity verifies and reports exact key_fingerprint.
        let verified = match verify_bound_signature(&reg, "alice", &pk_a, &preimage, &sig_a) {
            Ok(v) => v,
            Err(err) => return Err(TestCaseError::fail(format!("bound verify failed: {err:?}"))),
        };
        prop_assert_eq!(verified.identity, "alice");
        prop_assert_eq!(verified.key_fingerprint, key_fingerprint(&pk_a));

        // Claiming "bob" with alice's bound key fails as IdentityMismatch.
        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &pk_a, &preimage, &sig_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected IdentityMismatch");

        // Unbound key B passes signature presence, but fails bound verification.
        prop_assert!(verify_signature_presence(&pk_b, &preimage, &sig_b).is_ok());
        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &pk_b, &preimage, &sig_b),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");

        // Retiring "alice" removes the binding and causes subsequent checks to fail.
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert!(!reg.is_bound("alice", &pk_a));
        prop_assert!(matches!(
            verify_bound_signature(&reg, "alice", &pk_a, &preimage, &sig_a),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");
    }

    /// B08: `exclusion` enforces scope, trust_domain, authorization, retention,
    /// and tombstone-vs-content rules; `plan_exchange` never leaks out-of-scope
    /// or cross-tenant records and respects capacity bounds.
    #[test]
    fn prop_b08_scope_exclusion_capacity_and_convergence(
        admitted_at in 10u64..500,
        retention in 10u64..200,
        cap in 1usize..6,
        record_count in 1usize..10,
    ) {
        let cfg = SyncScopeConfig::new("scope/a", "tenant/x")
            .with_capacity(cap)
            .with_retention(retention);
        let now = admitted_at + retention - 1;

        let good = ScopedRecord::live("r-good", "scope/a", "tenant/x", "d1", admitted_at);
        prop_assert_eq!(exclusion(&good, ObjectKind::Content, &cfg, now), None);

        // At exactly admitted_at + retention, record is expired.
        prop_assert_eq!(
            exclusion(&good, ObjectKind::Content, &cfg, admitted_at + retention),
            Some(Exclusion::ExpiredRetention)
        );

        let wrong_scope = ScopedRecord::live("r-ws", "scope/b", "tenant/x", "d2", admitted_at);
        prop_assert_eq!(
            exclusion(&wrong_scope, ObjectKind::Content, &cfg, now),
            Some(Exclusion::OutsideScope)
        );

        let wrong_tenant = ScopedRecord::live("r-wt", "scope/a", "tenant/y", "d3", admitted_at);
        prop_assert_eq!(
            exclusion(&wrong_tenant, ObjectKind::Content, &cfg, now),
            Some(Exclusion::TenantBoundary)
        );

        let mut unauth = good.clone();
        unauth.authorized = false;
        prop_assert_eq!(
            exclusion(&unauth, ObjectKind::Content, &cfg, now),
            Some(Exclusion::NotAuthorized)
        );

        let tomb = ScopedRecord::tombstone("r-tomb", "scope/a", "tenant/x", admitted_at);
        prop_assert_eq!(
            exclusion(&tomb, ObjectKind::Content, &cfg, now),
            Some(Exclusion::DeletedByPolicy)
        );
        prop_assert_eq!(exclusion(&tomb, ObjectKind::Tombstone, &cfg, now), None);

        // Build local set with `record_count` in-scope records plus 1 cross-tenant record.
        let mut local: Vec<ScopedRecord> = (0..record_count)
            .map(|i| {
                ScopedRecord::live(
                    format!("rec-{i:02}"),
                    "scope/a",
                    "tenant/x",
                    format!("dig-{i}"),
                    admitted_at,
                )
            })
            .collect();
        local.push(wrong_tenant);

        let (kept, _held) = within_capacity(&local, &cfg, now);
        prop_assert!(kept.len() <= cap);

        let policy = full_policy("scope/a");
        let gate = GateEvidence::all_pass();

        // Exchange against empty remote respects capacity and never pushes cross-tenant record.
        let plan = plan_exchange(&cfg, &local, &[], Some(&policy), &gate, now);
        prop_assert!(plan.push_content.len() <= cap);
        prop_assert!(!plan.push_content.iter().any(|id| id == "r-wt"));

        // Identical in-scope live sets converge with zero pending transfers.
        let in_scope_only: Vec<ScopedRecord> = local
            .into_iter()
            .filter(|r| r.trust_domain == "tenant/x")
            .take(cap)
            .collect();
        let converged_plan = plan_exchange(
            &cfg,
            &in_scope_only,
            &in_scope_only,
            Some(&policy),
            &gate,
            now,
        );
        prop_assert!(converged_plan.converged());
        prop_assert!(!converged_plan.has_pending_transfer());
    }
}
