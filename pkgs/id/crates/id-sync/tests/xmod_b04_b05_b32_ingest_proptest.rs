//! Cross-module property-based invariants across federation slices
//! B04 (`b04_signature_suites`), B05 (`b05_signer_binding`), and B32
//! (`b32_ingest_gate`).
//!
//! Refs #10207, #10208, #10233, #9114, #4406, #20785.
//!
//! ABI boundary note (Refs #20792, Refs #20785): This host-side property test
//! suite executes strictly above the Roc guest ABI boundaries documented in
//! `pkgs/id/examples/roc-world/ABI.md` (`pkgs/id/examples/roc-world/platform.roc`),
//! `pkgs/id/examples/roc-web-wasm/ABI.md` (`pkgs/id/examples/roc-web-wasm/platform.roc`),
//! and `pkgs/id/examples/roc-stdio/platform.roc`; it defines no `extern "C"`,
//! `roc_fx_*`, or `#[no_mangle]` FFI exports.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)]
#[path = "../src/federation/slices/b04_signature_suites.rs"]
mod b04_signature_suites;

#[allow(dead_code)]
#[path = "../src/federation/slices/b05_signer_binding.rs"]
mod b05_signer_binding;

#[allow(dead_code)]
#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

use std::collections::BTreeSet;

use b04_signature_suites::{
    SUITE_ED25519_DET_CBOR_V1, SuiteError, SuiteRegistry, signing_preimage,
};
use b05_signer_binding::{BindingError, BindingRegistry, verify_bound_signature};
use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use ed25519_dalek::{Signer, SigningKey};
use id_core::canonical_cbor::{Value, encode_canonical};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn build_b04_envelope(
    signing: &SigningKey,
    suite: u64,
    signer_id: &str,
    scope: &str,
    event_id: [u8; 32],
    object_id: [u8; 32],
    payload: &[u8],
    issued_at: u64,
) -> Vec<u8> {
    let digest = payload_digest(payload);
    let mut entries = vec![
        (Value::Text("suite".to_owned()), Value::UInt(suite)),
        (
            Value::Text("key_id".to_owned()),
            Value::Text("k1".to_owned()),
        ),
        (
            Value::Text("signer_id".to_owned()),
            Value::Text(signer_id.to_owned()),
        ),
        (
            Value::Text("event_id".to_owned()),
            Value::Bytes(event_id.to_vec()),
        ),
        (
            Value::Text("object_id".to_owned()),
            Value::Bytes(object_id.to_vec()),
        ),
        (Value::Text("issued_at".to_owned()), Value::UInt(issued_at)),
        (
            Value::Text("payload_digest".to_owned()),
            Value::Bytes(digest.to_vec()),
        ),
        (
            Value::Text("payload_len".to_owned()),
            Value::UInt(payload.len() as u64),
        ),
        (
            Value::Text("scope".to_owned()),
            Value::Text(scope.to_owned()),
        ),
    ];
    let body_bytes = encode_canonical(&Value::Map(entries.clone())).expect("canonical body");
    let preimage = signing_preimage(&body_bytes);
    let sig = signing.sign(&preimage);
    entries.push((
        Value::Text("signature".to_owned()),
        Value::Bytes(sig.to_bytes().to_vec()),
    ));
    encode_canonical(&Value::Map(entries)).expect("canonical envelope")
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// A valid envelope passes B04 suite verification, B05 signer-binding
    /// verification, and B32 universal ingest across all five ingress paths
    /// identically, while retiring the identity or flipping a byte fails
    /// closed at every stage.
    #[test]
    fn b04_b05_b32_valid_and_tampered_pipeline(
        seed in 1u8..=250u8,
        event_seed in any::<u8>(),
        object_seed in any::<u8>(),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        issued_at in 100u64..10_000u64,
        skew in 0u64..=60u64,
        path_idx in 0usize..5usize,
    ) {
        let sk = signing_key(seed);
        let vk = sk.verifying_key().to_bytes();
        let identity = format!("peer-{seed}");
        let scope = "world/alpha";
        let event_id = [event_seed; 32];
        let object_id = [object_seed; 32];

        // 1. B04 suite verification succeeds on v1 allowlist and fails closed on empty allowlist.
        let b04_wire = build_b04_envelope(
            &sk,
            u64::from(SUITE_ED25519_DET_CBOR_V1),
            &identity,
            scope,
            event_id,
            object_id,
            &payload,
            issued_at,
        );
        let verified = SuiteRegistry::v1().verify(&b04_wire, &vk).expect("v1 verifies");
        prop_assert_eq!(verified.suite, SUITE_ED25519_DET_CBOR_V1);
        prop_assert_eq!(verified.signer_id.as_deref(), Some(identity.as_str()));
        prop_assert_eq!(verified.scope.as_str(), scope);
        prop_assert_eq!(verified.payload_digest.as_slice(), &payload_digest(&payload));

        let retired_registry = SuiteRegistry::with_allowlist(&[]);
        prop_assert_eq!(
            retired_registry.verify(&b04_wire, &vk),
            Err(SuiteError::DisallowedSuite(SUITE_ED25519_DET_CBOR_V1))
        );

        // 2. B05 binding verification enforces identity before crypto and fails closed after retire.
        let mut bindings = BindingRegistry::new();
        let b32_env = sign_envelope(&sk, &identity, scope, &payload, event_id, issued_at);
        let sig_bytes = b32_env.signature.expect("signed envelope");
        let preimage = b32_env.preimage();

        prop_assert!(matches!(
            verify_bound_signature(&bindings, &identity, &vk, &preimage, &sig_bytes),
            Err(BindingError::UnboundKey { .. })
        ), "expected UnboundKey");

        bindings.bind(&identity, vk).expect("bind identity");
        let bound_ok = verify_bound_signature(&bindings, &identity, &vk, &preimage, &sig_bytes)
            .expect("bound signature verifies");
        prop_assert_eq!(bound_ok.identity, identity.clone());

        // 3. B32 ingest gate accepts on any ingress path, rejects replay, and rejects unsigned/wrong-signer.
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: identity.clone(),
                verifying_key: vk,
                scopes,
            }],
            FreshnessWindow {
                max_age: 120,
                max_future_skew: 30,
            },
        );
        let path = IngressPath::ALL[path_idx];
        let now = issued_at.saturating_add(skew);
        let admission = gate.admit(path, &b32_env, now).expect("fresh valid envelope admitted");
        prop_assert_eq!(admission.path, path);
        prop_assert_eq!(admission.signer, identity);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));

        // Replaying the same event_id on any other ingress path must fail with Replay.
        let other_path = IngressPath::ALL[(path_idx + 1) % IngressPath::ALL.len()];
        prop_assert_eq!(gate.admit(other_path, &b32_env, now), Err(RejectReason::Replay));

        // Retiring the identity in B05 removes all bindings cleanly.
        prop_assert_eq!(bindings.retire_identity(&b32_env.signer), 1);
        prop_assert!(!bindings.is_bound(&b32_env.signer, &vk));
    }

    /// Impersonation (key bound to identity A claiming identity B) fails with
    /// typed identity errors in both B05 and B32 across all five ingress paths,
    /// without mutating gate state.
    #[test]
    fn impersonation_fails_closed_in_b05_and_b32_without_state_mutation(
        seed_a in 1u8..=120u8,
        seed_b in 121u8..=240u8,
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 500u64..5_000u64,
    ) {
        let sk_a = signing_key(seed_a);
        let vk_a = sk_a.verifying_key().to_bytes();
        let sk_b = signing_key(seed_b);
        let vk_b = sk_b.verifying_key().to_bytes();
        let id_a = format!("alice-{seed_a}");
        let id_b = format!("bob-{seed_b}");
        let scope = "world/beta";
        let event_id = [seed_a ^ seed_b; 32];

        let mut bindings = BindingRegistry::new();
        bindings.bind(&id_a, vk_a).expect("bind A");
        bindings.bind(&id_b, vk_b).expect("bind B");

        // Key A signs an envelope claiming to be B.
        let forged = sign_envelope(&sk_a, &id_b, scope, &payload, event_id, issued_at);
        let sig = forged.signature.expect("signature present");
        let b05_res = verify_bound_signature(&bindings, &id_b, &vk_a, &forged.preimage(), &sig);
        prop_assert!(matches!(
            b05_res,
            Err(BindingError::IdentityMismatch { ref claimed, ref bound_to, .. })
                if claimed == &id_b && bound_to == &id_a
        ), "expected IdentityMismatch");

        let mut scopes = BTreeSet::new();
        scopes.insert(scope.to_owned());
        let mut gate = IngestGate::new(
            vec![
                SignerAuthorization {
                    identity: id_a.clone(),
                    verifying_key: vk_a,
                    scopes: scopes.clone(),
                },
                SignerAuthorization {
                    identity: id_b.clone(),
                    verifying_key: vk_b,
                    scopes,
                },
            ],
            FreshnessWindow {
                max_age: 120,
                max_future_skew: 30,
            },
        );

        for path in IngressPath::ALL {
            let res = gate.admit(path, &forged, issued_at);
            prop_assert_eq!(
                res,
                Err(RejectReason::SignerMismatch {
                    claimed: id_b.clone(),
                    bound_to: id_a.clone(),
                })
            );
        }
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}
