//! ABI.md drift-audit note (2027-01-01): pure Rust host-side property test.
//! Verifies `id_sync::federation::slices::b32_ingest_gate` only; defines no
//! `wasm32` `web_*` exports, `plaza_*` guest ABI v1 symbols, or
//! `roc_init`/`roc_update`/`roc_view` native stdio callbacks.
//! Property-based tests for `id_sync::federation::slices::b32_ingest_gate` (Refs #10233).
//!
//! Covers `FreshnessWindow` saturating boundary semantics, `Envelope::preimage` domain prefix and
//! field sensitivity, universal `IngressPath` parity and replay rejection, and strict rejection
//! precedence with state invariance on refusal.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, ED25519_SIGNATURE_LEN, EventId, FreshnessWindow, IngestGate, IngressPath,
    LogicalTime, RejectReason, SignerAuthorization, payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn ident_strategy() -> impl Strategy<Value = String> {
    prop::collection::vec(b'a'..=b'z', 1..16)
        .prop_map(|bytes| bytes.into_iter().map(char::from).collect())
}

fn bytes32_strategy() -> impl Strategy<Value = [u8; 32]> {
    prop::array::uniform32(any::<u8>())
}

fn path_index_strategy() -> impl Strategy<Value = usize> {
    0usize..IngressPath::ALL.len()
}

fn make_auth(signing_key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key.verifying_key().to_bytes(),
        scopes,
    }
}

proptest! {
    #[test]
    fn freshness_window_saturating_boundaries(
        issued_at in any::<LogicalTime>(),
        now in any::<LogicalTime>(),
        max_age in any::<LogicalTime>(),
        max_future_skew in any::<LogicalTime>(),
    ) {
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let expected = issued_at <= now.saturating_add(max_future_skew)
            && now <= issued_at.saturating_add(max_age);
        prop_assert_eq!(win.is_within(issued_at, now), expected);
        prop_assert!(win.is_within(now, now));
    }

    #[test]
    fn envelope_preimage_domain_prefix_and_field_sensitivity(
        seed in bytes32_strategy(),
        signer in ident_strategy(),
        other_signer in ident_strategy(),
        scope in ident_strategy(),
        other_scope in ident_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in bytes32_strategy(),
        issued_at in any::<LogicalTime>(),
    ) {
        prop_assume!(signer != other_signer);
        prop_assume!(scope != other_scope);

        let signing_key = SigningKey::from_bytes(&seed);
        let env = sign_envelope(&signing_key, &signer, &scope, &payload, event_id, issued_at);

        prop_assert!(env.signature.is_some());
        prop_assert_eq!(env.payload_digest, payload_digest(&payload));

        let base_preimage = env.preimage();
        prop_assert!(base_preimage.starts_with(b"id-sync/b32-ingest-gate/v1"));

        let mut env_signer = env.clone();
        env_signer.signer = other_signer;
        prop_assert_ne!(env_signer.preimage(), base_preimage.clone());

        let mut env_scope = env.clone();
        env_scope.scope = other_scope;
        prop_assert_ne!(env_scope.preimage(), base_preimage.clone());

        let mut env_event = env.clone();
        env_event.event_id[0] ^= 0xff;
        prop_assert_ne!(env_event.preimage(), base_preimage.clone());

        let mut env_time = env.clone();
        env_time.issued_at = issued_at.wrapping_add(1);
        prop_assert_ne!(env_time.preimage(), base_preimage.clone());

        let mut env_digest = env;
        env_digest.payload_digest[0] ^= 0xff;
        prop_assert_ne!(env_digest.preimage(), base_preimage);
    }

    #[test]
    fn gate_admits_across_all_ingress_paths_and_blocks_cross_path_replay(
        seed in bytes32_strategy(),
        signer in ident_strategy(),
        scope in ident_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in bytes32_strategy(),
        base_time in 1_000u64..100_000u64,
        max_age in 0u64..500u64,
        max_future_skew in 0u64..500u64,
        first_path_idx in path_index_strategy(),
        replay_path_idx in path_index_strategy(),
    ) {
        let signing_key = SigningKey::from_bytes(&seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let mut gate = IngestGate::new(vec![make_auth(&signing_key, &signer, &scope)], win);
        prop_assert_eq!(gate.signer_count(), 1);
        prop_assert_eq!(gate.freshness(), win);
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);

        let env = sign_envelope(&signing_key, &signer, &scope, &payload, event_id, base_time);
        let first_path = IngressPath::ALL[first_path_idx];
        let replay_path = IngressPath::ALL[replay_path_idx];

        let admitted = gate.admit(first_path, &env, base_time);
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
        prop_assert_eq!(gate.admitted_digest(&event_id), Some(&env.payload_digest));

        let replay = gate.admit(replay_path, &env, base_time);
        prop_assert_eq!(&replay, &Err(RejectReason::Replay));
        if let Err(reason) = replay {
            prop_assert!(reason.is_replay());
            prop_assert!(!reason.is_freshness_error());
        }
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn gate_rejection_precedence_and_state_invariance(
        seed in bytes32_strategy(),
        unknown_seed in bytes32_strategy(),
        signer in ident_strategy(),
        other_signer in ident_strategy(),
        scope in ident_strategy(),
        other_scope in ident_strategy(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in bytes32_strategy(),
        now in 10_000u64..100_000u64,
        max_age in 1u64..500u64,
        max_future_skew in 1u64..500u64,
        path_idx in path_index_strategy(),
        flip_idx in 0usize..ED25519_SIGNATURE_LEN,
        flip_bit in 0u8..8u8,
    ) {
        prop_assume!(seed != unknown_seed);
        prop_assume!(signer != other_signer);
        prop_assume!(scope != other_scope);

        let signing_key = SigningKey::from_bytes(&seed);
        let unknown_key = SigningKey::from_bytes(&unknown_seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let path = IngressPath::ALL[path_idx];
        let mut gate = IngestGate::new(vec![make_auth(&signing_key, &signer, &scope)], win);

        // 1. Unsigned takes precedence over all other checks.
        let mut unsigned_env = sign_envelope(&unknown_key, &other_signer, &other_scope, &[], event_id, now);
        unsigned_env.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned_env, now), Err(RejectReason::Unsigned));
        prop_assert_eq!(gate.admitted_count(), 0);

        // 2. UnknownSigner fails closed.
        let unknown_env = sign_envelope(&unknown_key, &signer, &scope, &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &unknown_env, now), Err(RejectReason::UnknownSigner));
        prop_assert_eq!(gate.admitted_count(), 0);

        // 3. SignerMismatch precedes signature verification.
        let mut mismatch_env = sign_envelope(&signing_key, &other_signer, &scope, &payload, event_id, now);
        if let Some(sig) = mismatch_env.signature.as_mut() {
            sig[flip_idx] ^= 1u8 << flip_bit;
        }
        prop_assert_eq!(
            gate.admit(path, &mismatch_env, now),
            Err(RejectReason::SignerMismatch {
                claimed: other_signer,
                bound_to: signer.clone(),
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // 4. InvalidSignature rejects corrupted signature for bound signer.
        let mut bad_sig_env = sign_envelope(&signing_key, &signer, &scope, &payload, event_id, now);
        if let Some(sig) = bad_sig_env.signature.as_mut() {
            sig[flip_idx] ^= 1u8 << flip_bit;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig_env, now), Err(RejectReason::InvalidSignature));
        prop_assert_eq!(gate.admitted_count(), 0);

        // 5. SemanticInvalid rejects empty payload, empty scope, or digest mismatch.
        let empty_payload_env = sign_envelope(&signing_key, &signer, &scope, &[], event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_payload_env, now), Err(RejectReason::SemanticInvalid));
        let empty_scope_env = sign_envelope(&signing_key, &signer, "", &payload, event_id, now);
        prop_assert_eq!(gate.admit(path, &empty_scope_env, now), Err(RejectReason::SemanticInvalid));
        prop_assert_eq!(gate.admitted_count(), 0);

        // 6. NotAuthorized rejects validly signed unauthorized scope.
        let unauth_env = sign_envelope(&signing_key, &signer, &other_scope, &payload, event_id, now);
        prop_assert_eq!(
            gate.admit(path, &unauth_env, now),
            Err(RejectReason::NotAuthorized { scope: other_scope })
        );
        prop_assert_eq!(gate.admitted_count(), 0);

        // 7. FutureSkew and Stale freshness checks.
        let future_ts = now + max_future_skew + 1;
        let future_env = sign_envelope(&signing_key, &signer, &scope, &payload, event_id, future_ts);
        let future_res = gate.admit(path, &future_env, now);
        prop_assert_eq!(&future_res, &Err(RejectReason::FutureSkew));
        if let Err(reason) = future_res {
            prop_assert!(reason.is_freshness_error());
            prop_assert!(!reason.is_replay());
        }

        let stale_ts = now - max_age - 1;
        let stale_env = sign_envelope(&signing_key, &signer, &scope, &payload, event_id, stale_ts);
        let stale_res = gate.admit(path, &stale_env, now);
        prop_assert_eq!(&stale_res, &Err(RejectReason::Stale));
        if let Err(reason) = stale_res {
            prop_assert!(reason.is_freshness_error());
            prop_assert!(!reason.is_replay());
        }

        // State remains completely unchanged after all rejections.
        prop_assert_eq!(gate.admitted_count(), 0);
        let check_id: EventId = event_id;
        prop_assert!(!gate.is_admitted(&check_id));
    }
}
