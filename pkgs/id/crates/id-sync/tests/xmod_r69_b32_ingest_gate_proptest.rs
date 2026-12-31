//! Property-based audit tests for `id_sync::federation::slices::b32_ingest_gate`
//! (Run 69, Refs #4406).
//!
//! Verifies uniform enforcement across all 5 `IngressPath` variants, canonical
//! preimage field binding, `FreshnessWindow` saturating boundary semantics,
//! strict 6-stage rejection precedence, and all-or-nothing gate state on refusal.
//!
//! ABI drift-audit scope (Run 223, 2026-12-31T12:06:40Z):
//! Pure Rust property-based test suite exercising `id_sync::federation::slices::b32_ingest_gate`
//! ingress enforcement and rejection precedence; defines no `extern "C"` FFI exports,
//! host shims, or Roc platform bindings. Audited against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`, `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and `pkgs/id/examples/roc-stdio/platform.roc`:
//! zero ABI drift observed.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn prop_uniform_admission_across_all_ingress_paths_and_replay_rejection(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=64),
        issued_at in 100u64..=10_000u64,
        age in 0u64..=60u64,
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-alpha".to_owned());

        let auth = SignerAuthorization {
            identity: "peer-alpha".to_owned(),
            verifying_key: vk,
            scopes,
        };
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let env = sign_envelope(&signing, "peer-alpha", "scope-alpha", &payload, event_id, issued_at);
        let now = issued_at + age;

        let mut labels = BTreeSet::new();
        for path in IngressPath::ALL {
            labels.insert(path.as_str());
            let mut gate = IngestGate::new(vec![auth.clone()], window);
            prop_assert_eq!(gate.signer_count(), 1);
            prop_assert_eq!(gate.freshness(), window);

            let admitted = match gate.admit(path, &env, now) {
                Ok(a) => a,
                Err(err) => {
                    prop_assert!(false, "expected admission on {:?}, got {:?}", path, err);
                    return Ok(());
                }
            };
            prop_assert_eq!(admitted.signer, "peer-alpha");
            prop_assert_eq!(admitted.scope, "scope-alpha");
            prop_assert_eq!(admitted.event_id, event_id);
            prop_assert_eq!(admitted.path, path);
            prop_assert_eq!(gate.admitted_count(), 1);
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

            // Replay on any path is rejected without mutating state
            let replay = gate.admit(IngressPath::Remote, &env, now);
            prop_assert_eq!(replay, Err(RejectReason::Replay));
            prop_assert!(RejectReason::Replay.is_replay());
            prop_assert!(!RejectReason::Replay.is_freshness_error());
            prop_assert_eq!(gate.admitted_count(), 1);
        }
        prop_assert_eq!(labels.len(), IngressPath::ALL.len());
    }

    #[test]
    fn prop_freshness_window_agrees_with_gate_and_saturates(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=32),
        issued_at in any::<u64>(),
        now in any::<u64>(),
        max_age in 0u64..=5_000u64,
        max_future_skew in 0u64..=5_000u64,
        path in arb_ingress_path(),
    ) {
        let signing = SigningKey::from_bytes(&seed);
        let vk = signing.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("scope-a".to_owned());

        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "signer-a".to_owned(),
                verifying_key: vk,
                scopes,
            }],
            window,
        );
        let env = sign_envelope(&signing, "signer-a", "scope-a", &payload, event_id, issued_at);
        let res = gate.admit(path, &env, now);

        if window.is_within(issued_at, now) {
            prop_assert!(res.is_ok());
            prop_assert_eq!(gate.admitted_count(), 1);
        } else {
            match res {
                Err(reason) => {
                    prop_assert!(reason.is_freshness_error());
                    prop_assert!(!reason.is_replay());
                    if issued_at > now.saturating_add(max_future_skew) {
                        prop_assert_eq!(reason, RejectReason::FutureSkew);
                    } else {
                        prop_assert_eq!(reason, RejectReason::Stale);
                    }
                    prop_assert_eq!(gate.admitted_count(), 0);
                }
                Ok(_) => prop_assert!(false, "out-of-window envelope should be rejected"),
            }
        }
    }

    #[test]
    fn prop_gate_rejection_precedence_and_atomicity(
        seed_known in any::<[u8; 32]>(),
        seed_unknown in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in proptest::collection::vec(any::<u8>(), 1..=48),
        path in arb_ingress_path(),
    ) {
        let key_known = SigningKey::from_bytes(&seed_known);
        let key_unknown = SigningKey::from_bytes(&seed_unknown);
        prop_assume!(key_known.verifying_key() != key_unknown.verifying_key());

        let mut scopes = BTreeSet::new();
        scopes.insert("allowed".to_owned());
        let window = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(
            vec![SignerAuthorization {
                identity: "alice".to_owned(),
                verifying_key: key_known.verifying_key().to_bytes(),
                scopes,
            }],
            window,
        );

        let base = sign_envelope(&key_known, "alice", "allowed", &payload, event_id, 500);

        // 1. Unsigned
        let mut unsigned = base.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 500), Err(RejectReason::Unsigned));

        // 2. UnknownSigner
        let unknown_env = sign_envelope(&key_unknown, "bob", "allowed", &payload, event_id, 500);
        prop_assert_eq!(gate.admit(path, &unknown_env, 500), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch
        let mismatch_env = sign_envelope(&key_known, "mallory", "allowed", &payload, event_id, 500);
        prop_assert_eq!(
            gate.admit(path, &mismatch_env, 500),
            Err(RejectReason::SignerMismatch {
                claimed: "mallory".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );

        // 4. InvalidSignature (flipped signature bit or mutated preimage field)
        let mut bad_sig = base.clone();
        if let Some(ref mut s) = bad_sig.signature {
            s[0] ^= 0xFF;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, 500), Err(RejectReason::InvalidSignature));

        let mut mutated_scope = base.clone();
        mutated_scope.scope = "tampered".to_owned();
        prop_assert_ne!(mutated_scope.preimage(), base.preimage());
        prop_assert_eq!(gate.admit(path, &mutated_scope, 500), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid: empty payload, empty scope, mismatched digest
        let empty_payload = sign_envelope(&key_known, "alice", "allowed", &[], event_id, 500);
        prop_assert_eq!(gate.admit(path, &empty_payload, 500), Err(RejectReason::SemanticInvalid));

        let empty_scope = sign_envelope(&key_known, "alice", "", &payload, event_id, 500);
        prop_assert_eq!(gate.admit(path, &empty_scope, 500), Err(RejectReason::SemanticInvalid));

        let mut bad_payload_bytes = base.clone();
        bad_payload_bytes.payload[0] ^= 0x01;
        prop_assert_eq!(
            gate.admit(path, &bad_payload_bytes, 500),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. NotAuthorized
        let unauth = sign_envelope(&key_known, "alice", "forbidden", &payload, event_id, 500);
        prop_assert_eq!(
            gate.admit(path, &unauth, 500),
            Err(RejectReason::NotAuthorized {
                scope: "forbidden".to_owned(),
            })
        );

        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}
