#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn freshness_window_is_within_matches_saturating_bounds(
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
    }

    #[test]
    fn ingress_path_parity_admits_once_and_rejects_cross_path_replay(
        key_seed in any::<[u8; 32]>(),
        signer in "[a-z][a-z0-9_-]{0,15}",
        scope in "[a-z][a-z0-9:/_-]{0,15}",
        payload in proptest::collection::vec(any::<u8>(), 1..64),
        event_id in any::<[u8; 32]>(),
        now in 1_000u64..1_000_000u64,
        age in 0u64..=60u64,
        first_path_idx in 0usize..5usize,
        replay_path_idx in 0usize..5usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let auth = SignerAuthorization {
            identity: signer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        };
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert_eq!(gate.freshness(), win);

        let issued_at = now - age;
        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let first_path = IngressPath::ALL[first_path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];

        let admitted = gate.admit(first_path, &env, now);
        prop_assert_eq!(
            admitted,
            Ok(Admission {
                signer,
                scope,
                event_id,
                path: first_path,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));

        // Re-presenting on any path (including Local) must be rejected as Replay.
        let dup = gate.admit(replay_path, &env, now);
        prop_assert_eq!(dup, Err(RejectReason::Replay));
        prop_assert!(RejectReason::Replay.is_replay());
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn reject_precedence_and_atomic_non_mutation(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        signer in "[a-z][a-z0-9_-]{1,12}",
        wrong_signer in "[a-z][a-z0-9_-]{1,12}",
        scope in "[a-z][a-z0-9_-]{1,12}",
        other_scope in "[a-z][a-z0-9_-]{1,12}",
        payload in proptest::collection::vec(any::<u8>(), 1..32),
        event_id in any::<[u8; 32]>(),
        path_idx in 0usize..5usize,
        sig_flip_idx in 0usize..64usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let mut scopes = BTreeSet::new();
        scopes.insert(scope.clone());
        let auth = SignerAuthorization {
            identity: signer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            scopes,
        };
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![auth], win);
        let path = IngressPath::ALL[path_idx];
        let now = 10_000u64;

        let valid = sign_envelope(&key, &signer, &scope, &payload, event_id, now);

        // 1. Unsigned
        let mut unsigned = valid.clone();
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, now), Err(RejectReason::Unsigned));

        // 2. UnknownSigner (when other_seed != key_seed)
        if other_seed != key_seed {
            let other_key = SigningKey::from_bytes(&other_seed);
            let unknown = sign_envelope(&other_key, &signer, &scope, &payload, event_id, now);
            prop_assert_eq!(gate.admit(path, &unknown, now), Err(RejectReason::UnknownSigner));
        }

        // 3. SignerMismatch
        if wrong_signer != signer {
            let mismatch = sign_envelope(&key, &wrong_signer, &scope, &payload, event_id, now);
            prop_assert_eq!(
                gate.admit(path, &mismatch, now),
                Err(RejectReason::SignerMismatch {
                    claimed: wrong_signer,
                    bound_to: signer.clone(),
                })
            );
        }

        // 4. InvalidSignature
        let mut bad_sig = valid.clone();
        let mut sig = bad_sig.signature.unwrap();
        sig[sig_flip_idx] ^= 0x01;
        bad_sig.signature = Some(sig);
        prop_assert_eq!(gate.admit(path, &bad_sig, now), Err(RejectReason::InvalidSignature));

        // 5. SemanticInvalid: payload mutated after signing (digest mismatch)
        let mut bad_payload = valid.clone();
        bad_payload.payload[0] ^= 0xff;
        prop_assert_eq!(gate.admit(path, &bad_payload, now), Err(RejectReason::SemanticInvalid));

        // 6. SemanticInvalid: empty payload signed validly
        let empty_payload = sign_envelope(&key, &signer, &scope, &[], event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload, now), Err(RejectReason::SemanticInvalid));

        // 7. NotAuthorized
        if other_scope != scope {
            let unauth = sign_envelope(&key, &signer, &other_scope, &payload, event_id, now);
            prop_assert_eq!(
                gate.admit(path, &unauth, now),
                Err(RejectReason::NotAuthorized { scope: other_scope })
            );
        }

        // 8. FutureSkew
        let future = sign_envelope(&key, &signer, &scope, &payload, event_id, now + 6);
        let future_err = gate.admit(path, &future, now).unwrap_err();
        prop_assert_eq!(future_err.clone(), RejectReason::FutureSkew);
        prop_assert!(future_err.is_freshness_error());

        // 9. Stale
        let stale = sign_envelope(&key, &signer, &scope, &payload, event_id, now - 61);
        let stale_err = gate.admit(path, &stale, now).unwrap_err();
        prop_assert_eq!(stale_err.clone(), RejectReason::Stale);
        prop_assert!(stale_err.is_freshness_error());

        // All refusals must leave gate state completely untouched.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }
}
