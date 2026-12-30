//! Cross-module property-based tests for federation slices `b04_signature_suites`,
//! `b05_signer_binding`, and `b07_conflict_report` (run 20261223-171131).
//!
//! Verifies B04 canonical CBOR signature suite verification and fail-closed
//! error taxonomy; B05 key-to-identity binding registry invariants, identity-
//! before-signature ordering, and legacy v1 preimage determinism; and B07
//! `VersionHeader` encode/decode round-trips, order-insensitive `policy_digest`,
//! and `ConflictStore` divergence detection, resolution, and expiry.
//!
//! ## ABI.md Boundary Note
//! Cross-module federation property tests for B04/B05/B07 in `id-sync` operate purely in Rust without exporting or consuming `roc_fx_*` / `roc_alloc` FFI symbols.
//! Canonical Roc host ABI specifications and platform bindings live in:
//! - `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`)
//! - `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`)
//! - `pkgs/id/examples/roc-stdio/platform.roc`
//! Verified zero FFI/binding drift at commit `3e085b864d676c8e4fef87a3905f38c7b256ea49` (Refs #20792, Refs #20785).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use id_sync::federation::slices::b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use id_sync::federation::slices::b05_signer_binding::{
    BindingError, BindingRegistry, LegacyBodyV1, legacy_preimage_v1, verify_bound_signature,
    verify_signature_presence,
};
use id_sync::federation::slices::b07_conflict_report::{
    ConflictStore, IngestOutcome, ReportStatus, RetentionPolicy, VersionHeader, conflict_key,
    policy_digest,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, SignerAuthorization, payload_digest,
};
use proptest::prelude::*;

fn build_signed_b04_envelope(
    signing_key: &SigningKey,
    suite: u64,
    key_id: &str,
    event_id: &[u8],
    object_id: &[u8],
    payload_digest_bytes: &[u8],
    payload_len: u64,
    issued_at: u64,
    scope: &str,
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
            Value::Bytes(object_id.to_vec()),
        ),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(payload_digest_bytes.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload_len),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
    ];
    let body_bytes = encode_canonical(&Value::Map(body_entries.clone())).unwrap();
    let preimage = signing_preimage(&body_bytes);
    let sig = signing_key.sign(&preimage).to_bytes().to_vec();

    let mut full_entries = body_entries;
    full_entries.push((Value::Text("signature".to_owned()), Value::Bytes(sig)));
    encode_canonical(&Value::Map(full_entries)).unwrap()
}

fn sign_b32_envelope(
    key: &SigningKey,
    signer: &str,
    scope: &str,
    event_id: [u8; 32],
    issued_at: u64,
    payload: Vec<u8>,
) -> Envelope {
    let mut env = Envelope {
        signer: signer.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        signature: None,
        scope: scope.to_owned(),
        payload_digest: payload_digest(&payload),
        payload,
        event_id,
        issued_at,
    };
    let sig = key.sign(&env.preimage()).to_bytes();
    env.signature = Some(sig);
    env
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn prop_b04_suite_registry_verify_and_fail_closed(
        key_seed in any::<[u8; 32]>(),
        event_id in prop::collection::vec(any::<u8>(), 1..33),
        object_id in prop::collection::vec(any::<u8>(), 1..33),
        digest_bytes in prop::collection::vec(any::<u8>(), 32..=32),
        payload_len in 0_u64..100_000,
        issued_at in 1_u64..2_000_000_000,
        unknown_suite in 2_u64..500,
    ) {
        let sk = SigningKey::from_bytes(&key_seed);
        let vk = sk.verifying_key().to_bytes();

        let env_bytes = build_signed_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            "key-v1",
            &event_id,
            &object_id,
            &digest_bytes,
            payload_len,
            issued_at,
            "sync",
        );

        let verified = SuiteRegistry::v1().verify(&env_bytes, &vk).unwrap();
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.key_id, "key-v1");
        prop_assert_eq!(verified.event_id, event_id);
        prop_assert_eq!(verified.object_id, object_id);
        prop_assert_eq!(verified.payload_digest, digest_bytes);
        prop_assert_eq!(verified.payload_len, payload_len);
        prop_assert_eq!(verified.issued_at, issued_at);
        prop_assert_eq!(verified.scope, "sync");

        // Empty allowlist fails closed with DisallowedSuite.
        let disallowed = SuiteRegistry::with_allowlist(&[]).verify(&env_bytes, &vk).unwrap_err();
        prop_assert_eq!(disallowed, SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1));

        // Unknown suite fails closed with UnknownSuite.
        let unknown_env = build_signed_b04_envelope(
            &sk,
            unknown_suite,
            "key-v1",
            &[1_u8],
            &[2_u8],
            &[3_u8; 32],
            0,
            issued_at,
            "sync",
        );
        let unknown_err = SuiteRegistry::v1().verify(&unknown_env, &vk).unwrap_err();
        prop_assert_eq!(unknown_err, SuiteError::UnknownSuite(unknown_suite));

        // Wrong verifying key fails closed with InvalidSignature.
        let other_seed = [key_seed[0].wrapping_add(1); 32];
        let other_vk = SigningKey::from_bytes(&other_seed).verifying_key().to_bytes();
        if other_vk != vk {
            let sig_err = SuiteRegistry::v1().verify(&env_bytes, &other_vk).unwrap_err();
            prop_assert_eq!(sig_err, SuiteError::InvalidSignature);
        }
    }

    #[test]
    fn prop_b05_binding_registry_identity_precedence_and_legacy_preimage(
        seed_a in any::<[u8; 32]>(),
        seed_b in any::<[u8; 32]>(),
        message in prop::collection::vec(any::<u8>(), 0..128),
        seq in 1_u64..10_000,
    ) {
        prop_assume!(seed_a != seed_b);
        let sk_a = SigningKey::from_bytes(&seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = SigningKey::from_bytes(&seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();

        let sig_a = sk_a.sign(&message).to_bytes();
        let sig_b = sk_b.sign(&message).to_bytes();

        // Presence check succeeds for any valid keypair, even before binding.
        prop_assert!(verify_signature_presence(&vk_a, &message, &sig_a).is_ok());

        let mut reg = BindingRegistry::new();
        // Unbound key fails with UnboundKey even when signature is valid.
        prop_assert!(matches!(
            verify_bound_signature(&reg, "alice", &vk_a, &message, &sig_a),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");

        // Bind alice -> vk_a (idempotent on repeat; conflicting identity refused).
        reg.bind("alice", vk_a).unwrap();
        reg.bind("alice", vk_a).unwrap();
        prop_assert!(matches!(
            reg.bind("bob", vk_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected IdentityMismatch");
        prop_assert!(reg.is_bound("alice", &vk_a));

        // Valid bound signature resolves VerifiedIdentity.
        let verified = verify_bound_signature(&reg, "alice", &vk_a, &message, &sig_a).unwrap();
        prop_assert_eq!(verified.identity, "alice");

        // Wrong claimed identity fails with IdentityMismatch before signature check.
        prop_assert!(matches!(
            verify_bound_signature(&reg, "bob", &vk_a, &message, &sig_a),
            Err(BindingError::IdentityMismatch { .. })
        ), "expected IdentityMismatch");

        // Tampered signature fails with BadSignature.
        let mut bad_sig = sig_a;
        bad_sig[0] ^= 0xFF;
        prop_assert_eq!(
            verify_bound_signature(&reg, "alice", &vk_a, &message, &bad_sig),
            Err(BindingError::BadSignature)
        );

        // Retiring alice removes all of alice's bindings; vk_b remains untouched.
        reg.bind("bob", vk_b).unwrap();
        prop_assert_eq!(reg.retire_identity("alice"), 1);
        prop_assert!(!reg.is_bound("alice", &vk_a));
        prop_assert!(verify_bound_signature(&reg, "bob", &vk_b, &message, &sig_b).is_ok());

        // LegacyBodyV1 preimage is deterministic and omits empty `after`.
        let json_body = serde_json::json!({"k": seq});
        let legacy = LegacyBodyV1 {
            author: "alice",
            seq,
            prev: "",
            kind: "note",
            body: &json_body,
            after: &[],
        };
        let bytes1 = legacy_preimage_v1(&legacy).unwrap();
        let bytes2 = legacy_preimage_v1(&legacy).unwrap();
        prop_assert_eq!(bytes1.clone(), bytes2);
        let as_str = std::str::from_utf8(&bytes1).unwrap();
        prop_assert!(!as_str.contains("\"after\""));
    }

    #[test]
    fn prop_b07_version_header_policy_digest_and_conflict_resolution(
        object_id in any::<[u8; 32]>(),
        root_id in any::<[u8; 32]>(),
        branch_a_id in any::<[u8; 32]>(),
        branch_b_id in any::<[u8; 32]>(),
        resolve_id in any::<[u8; 32]>(),
        body_bytes in prop::collection::vec(any::<u8>(), 0..64),
        retain_for in 10_u64..1_000,
    ) {
        prop_assume!(
            root_id != branch_a_id
                && root_id != branch_b_id
                && root_id != resolve_id
                && branch_a_id != branch_b_id
                && branch_a_id != resolve_id
                && branch_b_id != resolve_id
        );

        // 1. VersionHeader encode/decode round-trip.
        let hdr = VersionHeader {
            object_id,
            resolves: Some(conflict_key(&[branch_a_id, branch_b_id])),
            parents: vec![root_id],
            body: body_bytes.clone(),
        };
        let decoded = VersionHeader::decode(&hdr.encode()).unwrap();
        prop_assert_eq!(decoded, hdr);

        // 2. policy_digest is order-insensitive with respect to signers.
        let sk_a = SigningKey::from_bytes(&[11_u8; 32]);
        let sk_b = SigningKey::from_bytes(&[22_u8; 32]);
        let mut scopes = BTreeSet::new();
        scopes.insert("world".to_owned());
        let auth_a = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: sk_a.verifying_key().to_bytes(),
            scopes: scopes.clone(),
        };
        let auth_b = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: sk_b.verifying_key().to_bytes(),
            scopes,
        };
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let retention = RetentionPolicy { retain_for };
        let d1 = policy_digest(&[auth_a.clone(), auth_b.clone()], freshness, retention);
        let d2 = policy_digest(&[auth_b.clone(), auth_a.clone()], freshness, retention);
        prop_assert_eq!(d1, d2);

        // 3. ConflictStore lifecycle: root -> concurrent branches (Conflict) -> resolution (Resolved) -> expire.
        let mut store = ConflictStore::new(vec![auth_a, auth_b], freshness, retention);
        let now = 1_000_u64;

        let root_payload = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![],
            body: b"root".to_vec(),
        }
        .encode();
        let root_env = sign_b32_envelope(&sk_a, "alice", "world", root_id, now, root_payload);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &root_env, "peer-a", now).unwrap(),
            IngestOutcome::Applied
        );

        let a_payload = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![root_id],
            body: body_bytes.clone(),
        }
        .encode();
        let a_env = sign_b32_envelope(&sk_a, "alice", "world", branch_a_id, now + 1, a_payload);
        prop_assert_eq!(
            store.ingest(IngressPath::Remote, &a_env, "peer-a", now + 1).unwrap(),
            IngestOutcome::Applied
        );

        let b_payload = VersionHeader {
            object_id,
            resolves: None,
            parents: vec![root_id],
            body: b"branch-b".to_vec(),
        }
        .encode();
        let b_env = sign_b32_envelope(&sk_b, "bob", "world", branch_b_id, now + 2, b_payload);
        let report_id = match store.ingest(IngressPath::Remote, &b_env, "peer-b", now + 2).unwrap() {
            IngestOutcome::Conflict(id) => id,
            other => {
                prop_assert!(false, "expected Conflict, got {other:?}");
                unreachable!();
            }
        };
        prop_assert_eq!(store.open_report(&object_id), Some(report_id));
        let stored_report = store.report(&report_id).unwrap();
        prop_assert_eq!(stored_report.status, ReportStatus::Open);
        let ck = stored_report.report.conflict_key();
        let res_parents = stored_report.report.resolution_parents();

        // Resolve the open conflict.
        let res_payload = VersionHeader {
            object_id,
            resolves: Some(ck),
            parents: res_parents,
            body: b"merged".to_vec(),
        }
        .encode();
        let res_env = sign_b32_envelope(&sk_a, "alice", "world", resolve_id, now + 3, res_payload);
        prop_assert_eq!(
            store.ingest(IngressPath::Local, &res_env, "peer-a", now + 3).unwrap(),
            IngestOutcome::Resolved(report_id)
        );
        prop_assert!(store.open_report(&object_id).is_none());
        prop_assert!(matches!(
            store.report(&report_id).unwrap().status,
            ReportStatus::Resolved { .. }
        ), "expected Resolved");

        // Expire after retention window.
        let expired = store.expire(now + 2 + retain_for + 1);
        prop_assert_eq!(expired, 1);
        prop_assert!(store.report(&report_id).is_none());
    }
}
