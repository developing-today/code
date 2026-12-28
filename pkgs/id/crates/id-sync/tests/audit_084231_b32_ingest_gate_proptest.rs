#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Property-based audit tests for [`id_sync::federation::slices::b32_ingest_gate`] (Run 124).
//!
//! Covers `FreshnessWindow::is_within` boundary and overflow safety,
//! `IngressPath` metadata, and `IngestGate::admit` ordered fail-closed
//! checks (unsigned, unknown signer, signer mismatch, invalid signature,
//! semantic digest/empty checks, scope authorization, freshness skew/stale,
//! and cross-path replay rejection).
//!
//! Refs #10233, #9110.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn freshness_window_saturating_bounds_and_ingress_labels(
        max_age in any::<u64>(),
        max_future_skew in any::<u64>(),
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);

        let labels: BTreeSet<&str> = IngressPath::ALL.iter().map(|p| p.as_str()).collect();
        prop_assert_eq!(labels.len(), IngressPath::ALL.len());
        for label in labels {
            prop_assert!(!label.is_empty());
        }
    }

    #[test]
    fn ingest_gate_enforces_ordered_fail_closed_checks_across_all_paths(
        alice_seed in any::<[u8; 32]>(),
        bob_seed in any::<[u8; 32]>(),
        stranger_seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        scope in "[a-z]{2,10}",
        other_scope in "[a-z]{2,10}",
        now in 2_000u64..100_000,
        max_age in 10u64..1_000,
        max_future_skew in 1u64..100,
        path_idx in 0usize..5,
        replay_path_idx in 0usize..5,
        sig_flip in 0usize..64,
    ) {
        prop_assume!(scope != other_scope);

        let alice_key = SigningKey::from_bytes(&alice_seed);
        let bob_key = SigningKey::from_bytes(&bob_seed);
        let stranger_key = SigningKey::from_bytes(&stranger_seed);
        let alice_pk = alice_key.verifying_key().to_bytes();
        let bob_pk = bob_key.verifying_key().to_bytes();
        let stranger_pk = stranger_key.verifying_key().to_bytes();
        prop_assume!(alice_pk != bob_pk && alice_pk != stranger_pk && bob_pk != stranger_pk);

        let mut alice_scopes = BTreeSet::new();
        alice_scopes.insert(scope.clone());
        let mut bob_scopes = BTreeSet::new();
        bob_scopes.insert(other_scope.clone());

        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(
            vec![
                SignerAuthorization {
                    identity: "alice".to_owned(),
                    verifying_key: alice_pk,
                    scopes: alice_scopes,
                },
                SignerAuthorization {
                    identity: "bob".to_owned(),
                    verifying_key: bob_pk,
                    scopes: bob_scopes,
                },
            ],
            win,
        );
        prop_assert_eq!(gate.signer_count(), 2);
        prop_assert_eq!(gate.freshness(), win);
        prop_assert_eq!(gate.admitted_count(), 0);

        let path = IngressPath::ALL[path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];
        let valid_env = sign_envelope(&alice_key, "alice", &scope, &payload, event_id, now);

        // 1. Unsigned -> Unsigned.
        let mut unsigned = valid_env.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. Unknown key -> UnknownSigner.
        let unknown = sign_envelope(&stranger_key, "alice", &scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unknown, now),
            Err(RejectReason::UnknownSigner)
        );

        // 3. Key bound to bob claiming alice -> SignerMismatch.
        let mismatch = sign_envelope(&bob_key, "alice", &scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &mismatch, now),
            Err(RejectReason::SignerMismatch {
                claimed: "alice".to_owned(),
                bound_to: "bob".to_owned(),
            })
        );

        // 4. Corrupted signature -> InvalidSignature.
        let mut bad_sig = valid_env.clone();
        if let Some(ref mut sig) = bad_sig.signature {
            sig[sig_flip] ^= 0x01;
        }
        prop_assert_eq!(
            gate.admit(path, &bad_sig, now),
            Err(RejectReason::InvalidSignature)
        );

        // 5. Semantic invalid: payload mutated post-signing (digest mismatch) and empty payload/scope.
        let mut bad_payload = valid_env.clone();
        bad_payload.payload.push(0xFF);
        prop_assert_eq!(
            gate.admit(path, &bad_payload, now),
            Err(RejectReason::SemanticInvalid)
        );
        let empty_payload = sign_envelope(&alice_key, "alice", &scope, &[], event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_payload, now),
            Err(RejectReason::SemanticInvalid)
        );
        let empty_scope = sign_envelope(&alice_key, "alice", "", &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &empty_scope, now),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. Unauthorized scope -> NotAuthorized.
        let unauth_scope =
            sign_envelope(&alice_key, "alice", &other_scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth_scope, now),
            Err(RejectReason::NotAuthorized {
                scope: other_scope,
            })
        );

        // 7. Future skew -> FutureSkew.
        let future_env = sign_envelope(
            &alice_key,
            "alice",
            &scope,
            &payload,
            event_id,
            now + max_future_skew + 1,
        );
        let future_err = gate.admit(path, &future_env, now).unwrap_err();
        prop_assert_eq!(future_err.clone(), RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());
        prop_assert!(!future_err.is_replay());

        // 8. Stale -> Stale.
        let stale_env = sign_envelope(
            &alice_key,
            "alice",
            &scope,
            &payload,
            event_id,
            now - max_age - 1,
        );
        let stale_err = gate.admit(path, &stale_env, now).unwrap_err();
        prop_assert_eq!(stale_err.clone(), RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());
        prop_assert!(!stale_err.is_replay());

        // All refusals leave gate state untouched.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        // 9. Valid envelope is admitted cleanly.
        let admission = gate.admit(path, &valid_env, now).unwrap();
        prop_assert_eq!(admission.signer, "alice");
        prop_assert_eq!(admission.scope, scope);
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path);
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        let expected_digest = payload_digest(&payload);
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&expected_digest));

        // 10. Replay on any ingress path -> Replay.
        let replay_err = gate.admit(replay_path, &valid_env, now).unwrap_err();
        prop_assert_eq!(replay_err.clone(), RejectReason::Replay);
        prop_assert!(replay_err.is_replay());
        prop_assert!(!replay_err.is_freshness_error());
        prop_assert_eq!(gate.admitted_count(), 1);
    }
}
