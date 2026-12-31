//! Property-based audit suite for `id-sync` slice B32 (`b32_ingest_gate`).
//!
//! Covers ingress-path parity across all five `IngressPath` variants, canonical
//! length-prefixed preimage collision resistance, strict six-stage fail-closed
//! validation precedence with zero state mutation on rejection, `FreshnessWindow`
//! boundary agreement with `IngestGate::admit`, and multi-event replay isolation
//! (Refs #10233, #9110).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, Envelope, FreshnessWindow, IngestGate, IngressPath, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,15}"
}

fn non_empty_payload() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), 1..=64)
}

fn auth_for(key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn ingress_path_parity_and_first_admission_accounting(
        key_seed in any::<[u8; 32]>(),
        signer in ident_strategy(),
        scope in ident_strategy(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000u64,
        first_path_idx in 0usize..5usize,
        replay_path_idx in 0usize..5usize,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let window = FreshnessWindow {
            max_age: 120,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth_for(&key, &signer, &scope)], window);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), window);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        let envelope = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let first_path = IngressPath::ALL[first_path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];
        prop_assert!(!first_path.as_str().is_empty());

        let expected_digest = payload_digest(&payload);
        let admitted = gate.admit(first_path, &envelope, issued_at);
        prop_assert_eq!(
            admitted,
            Ok(Admission {
                signer: signer.clone(),
                scope: scope.clone(),
                event_id,
                path: first_path,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 1);
        prop_assert!(gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&expected_digest));

        // Re-presenting on any ingress path (including Local/Loopback) must be Replay.
        let replay = gate.admit(replay_path, &envelope, issued_at);
        prop_assert_eq!(&replay, &Err(RejectReason::Replay));
        if let Err(err) = replay {
            prop_assert!(err.is_replay());
            prop_assert!(!err.is_freshness_error());
            prop_assert!(!err.to_string().is_empty());
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn preimage_length_prefixing_prevents_field_boundary_collisions(
        key_seed in any::<[u8; 32]>(),
        signer in ident_strategy(),
        scope in ident_strategy(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000u64,
        boundary_char in "[a-z0-9]",
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let env_left = Envelope {
            signer: format!("{signer}{boundary_char}"),
            verifying_key: key.verifying_key().to_bytes(),
            signature: None,
            scope: scope.clone(),
            payload: payload.clone(),
            payload_digest: payload_digest(&payload),
            event_id,
            issued_at,
        };
        let env_right = Envelope {
            signer: signer.clone(),
            verifying_key: key.verifying_key().to_bytes(),
            signature: None,
            scope: format!("{boundary_char}{scope}"),
            payload: payload.clone(),
            payload_digest: payload_digest(&payload),
            event_id,
            issued_at,
        };

        // Determinism and boundary-shift separation.
        prop_assert_eq!(env_left.preimage(), env_left.preimage());
        prop_assert_ne!(env_left.preimage(), env_right.preimage());

        // Mutating a signed field after signing must fail signature verification.
        let mut tampered = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        tampered.issued_at = tampered.issued_at.wrapping_add(1);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 600,
        };
        let mut gate = IngestGate::new(vec![auth_for(&key, &signer, &scope)], window);
        prop_assert_eq!(
            gate.admit(IngressPath::Remote, &tampered, issued_at),
            Err(RejectReason::InvalidSignature)
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn validation_precedence_and_fail_closed_zero_mutation(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        signer in ident_strategy(),
        wrong_signer in ident_strategy(),
        scope in ident_strategy(),
        other_scope in ident_strategy(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..=1_000_000u64,
        sig_flip_idx in 0usize..64usize,
        sig_flip_mask in 1u8..=u8::MAX,
        path_idx in 0usize..5usize,
    ) {
        prop_assume!(signer != wrong_signer);
        prop_assume!(scope != other_scope);

        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        prop_assume!(key.verifying_key().to_bytes() != other_key.verifying_key().to_bytes());

        let path = IngressPath::ALL[path_idx];
        let window = FreshnessWindow {
            max_age: 120,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![auth_for(&key, &signer, &scope)], window);

        // 1. Unsigned wins even for an unknown signer.
        let mut unsigned = sign_envelope(&other_key, &wrong_signer, &other_scope, &payload, event_id, issued_at);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));

        // 2. UnknownSigner fails closed.
        let unknown = sign_envelope(&other_key, &signer, &scope, &payload, event_id, issued_at);
        prop_assert_eq!(gate.admit(path, &unknown, issued_at), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch wins before signature validity or scope checks.
        let mismatch = sign_envelope(&key, &wrong_signer, &other_scope, &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &mismatch, issued_at),
            Err(RejectReason::SignerMismatch {
                claimed: wrong_signer,
                bound_to: signer.clone(),
            })
        );

        // 4. InvalidSignature fails when any signature bit is flipped.
        let mut bad_sig = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        if let Some(ref mut bytes) = bad_sig.signature {
            bytes[sig_flip_idx] ^= sig_flip_mask;
        }
        prop_assert_eq!(
            gate.admit(path, &bad_sig, issued_at),
            Err(RejectReason::InvalidSignature)
        );

        // 5. SemanticInvalid for empty payload, empty scope, or payload/digest mismatch.
        let empty_payload_env = sign_envelope(&key, &signer, &scope, &[], event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_payload_env, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        let empty_scope_env = sign_envelope(&key, &signer, "", &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &empty_scope_env, issued_at),
            Err(RejectReason::SemanticInvalid)
        );
        let mut bad_payload_env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        bad_payload_env.payload[0] ^= 0xff;
        prop_assert_eq!(
            gate.admit(path, &bad_payload_env, issued_at),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. NotAuthorized when signer does not hold the requested scope.
        let unauth_env = sign_envelope(&key, &signer, &other_scope, &payload, event_id, issued_at);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, issued_at),
            Err(RejectReason::NotAuthorized { scope: other_scope })
        );

        // Zero state mutation across all rejections.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn freshness_window_is_within_and_gate_boundary_agreement(
        key_seed in any::<[u8; 32]>(),
        signer in ident_strategy(),
        scope in ident_strategy(),
        payload in non_empty_payload(),
        event_id in any::<[u8; 32]>(),
        max_age in 0u64..=10_000u64,
        max_future_skew in 0u64..=10_000u64,
        issued_at in any::<u64>(),
        now in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![auth_for(&key, &signer, &scope)], window);
        let envelope = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);

        let expected_within = window.is_within(issued_at, now);
        let res = gate.admit(IngressPath::Hosted, &envelope, now);

        if expected_within {
            prop_assert!(res.is_ok());
            prop_assert_eq!(gate.admitted_count(), 1);
        } else if issued_at > now.saturating_add(max_future_skew) {
            prop_assert_eq!(&res, &Err(RejectReason::FutureSkew));
            if let Err(err) = res {
                prop_assert!(err.is_freshness_error());
                prop_assert!(!err.is_replay());
            }
            prop_assert_eq!(gate.admitted_count(), 0);
        } else {
            prop_assert_eq!(&res, &Err(RejectReason::Stale));
            if let Err(err) = res {
                prop_assert!(err.is_freshness_error());
                prop_assert!(!err.is_replay());
            }
            prop_assert_eq!(gate.admitted_count(), 0);
        }
    }

    #[test]
    fn distinct_events_same_payload_and_replay_isolation(
        key_seed in any::<[u8; 32]>(),
        signer in ident_strategy(),
        scope in ident_strategy(),
        payload_a in non_empty_payload(),
        payload_b in non_empty_payload(),
        event_ids in prop::collection::vec(any::<[u8; 32]>(), 1..=8),
        issued_at in 1_000u64..=1_000_000u64,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let mut gate = IngestGate::new(vec![auth_for(&key, &signer, &scope)], window);
        let digest_a = payload_digest(&payload_a);
        let mut seen = BTreeSet::new();

        for (idx, event_id) in event_ids.iter().copied().enumerate() {
            let path = IngressPath::ALL[idx % IngressPath::ALL.len()];
            let env = sign_envelope(&key, &signer, &scope, &payload_a, event_id, issued_at);
            let res = gate.admit(path, &env, issued_at);
            if seen.insert(event_id) {
                prop_assert!(res.is_ok());
                prop_assert_eq!(gate.admitted_digest(&event_id), Some(&digest_a));
            } else {
                prop_assert_eq!(res, Err(RejectReason::Replay));
            }
        }

        prop_assert_eq!(gate.admitted_count(), seen.len());

        // Re-presenting any admitted event_id with a different payload must still be Replay.
        if let Some(&first_id) = seen.iter().next() {
            let rebound = sign_envelope(&key, &signer, &scope, &payload_b, first_id, issued_at);
            prop_assert_eq!(
                gate.admit(IngressPath::Internal, &rebound, issued_at),
                Err(RejectReason::Replay)
            );
            prop_assert_eq!(gate.admitted_digest(&first_id), Some(&digest_a));
        }
    }
}
