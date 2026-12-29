//! Property-based invariants for `id_sync::federation::slices::b32_ingest_gate`
//! (Refs #10233, #9110, #4406).
//!
//! Strictly additive integration test suite with zero unwrap, expect, or panic
//! calls. Covers canonical preimage domain and field binding, path-invariant
//! admission across all five `IngressPath` variants, 6-stage rejection ordering
//! (`Unsigned` > `UnknownSigner`/`SignerMismatch` > `InvalidSignature` >
//! `SemanticInvalid` > `NotAuthorized` > `FutureSkew`/`Stale` > `Replay`),
//! saturating `FreshnessWindow` boundaries, fail-closed empty gates, and
//! all-or-nothing rejection state preservation.

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    payload_digest, sign_envelope,
};
use proptest::prelude::*;

fn arb_nonempty_label() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(b"abcdefghijklmnopqrstuvwxyz0123456789._:/-".to_vec()),
        1..=24,
    )
    .prop_map(|bytes| String::from_utf8(bytes).unwrap_or_else(|_| String::from("a")))
}

fn arb_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn make_auth(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn prop_preimage_determinism_domain_and_field_binding(
        key_seed in any::<[u8; 32]>(),
        signer in arb_nonempty_label(),
        scope in arb_nonempty_label(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        event_id in any::<[u8; 32]>(),
        issued_at in any::<u64>(),
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let env = sign_envelope(&key, &signer, &scope, &payload, event_id, issued_at);
        let pre = env.preimage();
        let expected_len = b"id-sync/b32-ingest-gate/v1".len()
            + 8 + signer.len()
            + 8 + 32
            + 8 + scope.len()
            + 8 + 32
            + 8 + 32
            + 8 + 8;

        prop_assert!(pre.starts_with(b"id-sync/b32-ingest-gate/v1"));
        prop_assert_eq!(pre.len(), expected_len);
        prop_assert_eq!(&pre, &env.preimage());

        // Mutating any signed field alters the canonical preimage.
        let mut diff_signer = env.clone();
        diff_signer.signer.push('x');
        prop_assert_ne!(&pre, &diff_signer.preimage());

        let mut diff_scope = env.clone();
        diff_scope.scope.push('y');
        prop_assert_ne!(&pre, &diff_scope.preimage());

        let mut diff_digest = env.clone();
        diff_digest.payload_digest[0] ^= 0x01;
        prop_assert_ne!(&pre, &diff_digest.preimage());

        let mut diff_event = env.clone();
        diff_event.event_id[0] ^= 0x01;
        prop_assert_ne!(&pre, &diff_event.preimage());

        let mut diff_time = env;
        diff_time.issued_at = issued_at.wrapping_add(1);
        prop_assert_ne!(&pre, &diff_time.preimage());
    }

    #[test]
    fn prop_all_ingress_paths_enforce_identical_admission_and_rejection(
        key_seed in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        event_id in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let env = sign_envelope(&key, "alice", "world:main", &payload, event_id, issued_at);
        let mut unsigned = env.clone();
        unsigned.signature = None;

        for path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["world:main"])], win);
            prop_assert_eq!(gate.admit(path, &unsigned, issued_at), Err(RejectReason::Unsigned));
            prop_assert_eq!(gate.admitted_count(), 0);

            let admitted = gate.admit(path, &env, issued_at);
            prop_assert_eq!(
                admitted,
                Ok(Admission {
                    signer: String::from("alice"),
                    scope: String::from("world:main"),
                    event_id,
                    path,
                })
            );
            prop_assert_eq!(gate.admitted_count(), 1);
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_digest(&event_id), Some(&payload_digest(&payload)));
        }
    }

    #[test]
    fn prop_stage_ordering_unsigned_and_binding_before_crypto(
        key_seed in any::<[u8; 32]>(),
        other_seed in any::<[u8; 32]>(),
        path in arb_path(),
        event_id in any::<[u8; 32]>(),
        sig_idx in 0usize..64,
    ) {
        prop_assume!(key_seed != other_seed);
        let key = SigningKey::from_bytes(&key_seed);
        let other_key = SigningKey::from_bytes(&other_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["s"])], win);

        // 1. Unsigned beats everything (unknown key, empty payload, stale timestamp).
        let mut unsigned = sign_envelope(&other_key, "bob", "", b"", event_id, 0);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 9999), Err(RejectReason::Unsigned));

        // 2. UnknownSigner beats bad signature and semantic errors.
        let mut unknown = sign_envelope(&other_key, "alice", "", b"", event_id, 100);
        if let Some(sig) = unknown.signature.as_mut()
            && let Some(b) = sig.get_mut(sig_idx)
        {
            *b ^= 0xFF;
        }
        prop_assert_eq!(gate.admit(path, &unknown, 100), Err(RejectReason::UnknownSigner));

        // 3. SignerMismatch beats bad signature.
        let mut mismatch = sign_envelope(&key, "mallory", "s", b"hi", event_id, 100);
        if let Some(sig) = mismatch.signature.as_mut()
            && let Some(b) = sig.get_mut(sig_idx)
        {
            *b ^= 0x01;
        }
        prop_assert_eq!(
            gate.admit(path, &mismatch, 100),
            Err(RejectReason::SignerMismatch {
                claimed: String::from("mallory"),
                bound_to: String::from("alice"),
            })
        );

        // 4. Bound signer with corrupted signature fails with InvalidSignature.
        let mut bad_sig = sign_envelope(&key, "alice", "s", b"hi", event_id, 100);
        if let Some(sig) = bad_sig.signature.as_mut()
            && let Some(b) = sig.get_mut(sig_idx)
        {
            *b ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &bad_sig, 100), Err(RejectReason::InvalidSignature));
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_semantic_and_scope_authorization_invariants(
        key_seed in any::<[u8; 32]>(),
        path in arb_path(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        flip_idx in 0usize..64,
        event_id in any::<[u8; 32]>(),
        unauthorized_scope in arb_nonempty_label(),
    ) {
        prop_assume!(unauthorized_scope != "allowed");
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["allowed"])], win);

        // Empty payload -> SemanticInvalid.
        let empty_payload = sign_envelope(&key, "alice", "allowed", b"", event_id, 100);
        prop_assert_eq!(gate.admit(path, &empty_payload, 100), Err(RejectReason::SemanticInvalid));

        // Empty scope -> SemanticInvalid.
        let empty_scope = sign_envelope(&key, "alice", "", &payload, event_id, 100);
        prop_assert_eq!(gate.admit(path, &empty_scope, 100), Err(RejectReason::SemanticInvalid));

        // Payload mutated after signing (digest mismatch) -> SemanticInvalid.
        let mut mutated = sign_envelope(&key, "alice", "allowed", &payload, event_id, 100);
        let idx = flip_idx % mutated.payload.len();
        if let Some(b) = mutated.payload.get_mut(idx) {
            *b ^= 0x01;
        }
        prop_assert_eq!(gate.admit(path, &mutated, 100), Err(RejectReason::SemanticInvalid));

        // Valid signature & semantics on unauthorized scope -> NotAuthorized.
        let wrong_scope = sign_envelope(&key, "alice", &unauthorized_scope, &payload, event_id, 100);
        prop_assert_eq!(
            gate.admit(path, &wrong_scope, 100),
            Err(RejectReason::NotAuthorized {
                scope: unauthorized_scope,
            })
        );
        prop_assert_eq!(gate.admitted_count(), 0);
    }

    #[test]
    fn prop_freshness_window_saturating_boundaries_and_gate_parity(
        key_seed in any::<[u8; 32]>(),
        path in arb_path(),
        issued_at in 100u64..100_000,
        max_age in 0u64..10_000,
        max_future_skew in 0u64..10_000,
        event_a in any::<[u8; 32]>(),
        event_b in any::<[u8; 32]>(),
    ) {
        prop_assume!(event_a != event_b);
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew,
        };

        // Exact inclusive bounds on FreshnessWindow::is_within.
        let oldest_now = issued_at.saturating_add(max_age);
        prop_assert!(win.is_within(issued_at, oldest_now));
        prop_assert!(!win.is_within(issued_at, oldest_now.saturating_add(1)));

        let earliest_now = issued_at.saturating_sub(max_future_skew);
        prop_assert!(win.is_within(issued_at, earliest_now));
        if earliest_now > 0 {
            prop_assert!(!win.is_within(issued_at, earliest_now.saturating_sub(1)));
        }

        // u64::MAX saturation never panics.
        prop_assert!(win.is_within(u64::MAX, u64::MAX));

        // Gate enforces exact Stale / FutureSkew errors outside the window.
        let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["s"])], win);
        let env_a = sign_envelope(&key, "alice", "s", b"ok", event_a, issued_at);
        let stale_err = gate.admit(path, &env_a, oldest_now.saturating_add(1));
        prop_assert_eq!(stale_err.as_ref().err(), Some(&RejectReason::Stale));
        if let Err(e) = stale_err {
            prop_assert!(e.is_freshness_error());
            prop_assert!(!e.is_replay());
        }

        if earliest_now > 0 {
            let skew_err = gate.admit(path, &env_a, earliest_now.saturating_sub(1));
            prop_assert_eq!(skew_err.as_ref().err(), Some(&RejectReason::FutureSkew));
            if let Err(e) = skew_err {
                prop_assert!(e.is_freshness_error());
            }
        }

        // Exact boundaries admit cleanly.
        prop_assert!(gate.admit(path, &env_a, oldest_now).is_ok());
        let env_b = sign_envelope(&key, "alice", "s", b"ok2", event_b, issued_at);
        prop_assert!(gate.admit(path, &env_b, earliest_now).is_ok());
        prop_assert_eq!(gate.admitted_count(), 2);
    }

    #[test]
    fn prop_replay_rejection_and_freshness_precedence(
        key_seed in any::<[u8; 32]>(),
        path_a in arb_path(),
        path_b in arb_path(),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        event_id in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
        max_age in 10u64..1_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age,
            max_future_skew: 5,
        };
        let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["s"])], win);
        let env = sign_envelope(&key, "alice", "s", &payload, event_id, issued_at);

        prop_assert!(gate.admit(path_a, &env, issued_at).is_ok());
        prop_assert_eq!(gate.admitted_count(), 1);

        // Fresh replay across any ingress path is rejected as Replay.
        let replay = gate.admit(path_b, &env, issued_at.saturating_add(max_age));
        prop_assert_eq!(replay.as_ref().err(), Some(&RejectReason::Replay));
        if let Err(e) = replay {
            prop_assert!(e.is_replay());
        }

        // Stale replay returns Stale (freshness check precedes replay check).
        let stale_replay = gate.admit(
            path_b,
            &env,
            issued_at.saturating_add(max_age).saturating_add(1),
        );
        prop_assert_eq!(stale_replay, Err(RejectReason::Stale));
        prop_assert_eq!(gate.admitted_count(), 1);
    }

    #[test]
    fn prop_empty_gate_fails_closed_for_all_signed_envelopes(
        key_seed in any::<[u8; 32]>(),
        path in arb_path(),
        payload in prop::collection::vec(any::<u8>(), 1..=32),
        event_id in any::<[u8; 32]>(),
        now in 0u64..10_000,
    ) {
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 100,
            max_future_skew: 100,
        };
        let mut gate = IngestGate::new(Vec::new(), win);
        let env = sign_envelope(&key, "alice", "s", &payload, event_id, now);

        prop_assert_eq!(gate.signer_count(), 0);
        prop_assert_eq!(gate.admit(path, &env, now), Err(RejectReason::UnknownSigner));
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
        prop_assert_eq!(gate.admitted_digest(&event_id), None);
    }

    #[test]
    fn prop_rejection_is_all_or_nothing_preserving_gate_state(
        key_seed in any::<[u8; 32]>(),
        valid_ids in prop::collection::btree_set(any::<[u8; 32]>(), 1..=8),
        bad_id in any::<[u8; 32]>(),
    ) {
        prop_assume!(!valid_ids.contains(&bad_id));
        let key = SigningKey::from_bytes(&key_seed);
        let win = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let mut gate = IngestGate::new(vec![make_auth("alice", &key, &["s"])], win);

        let mut expected_digests = BTreeSet::new();
        for (i, id) in valid_ids.iter().enumerate() {
            let msg = format!("payload-{i}");
            let env = sign_envelope(&key, "alice", "s", msg.as_bytes(), *id, 500);
            prop_assert!(gate.admit(IngressPath::Remote, &env, 500).is_ok());
            expected_digests.insert((*id, payload_digest(msg.as_bytes())));
        }

        let before_count = gate.admitted_count();
        prop_assert_eq!(before_count, valid_ids.len());

        // Attempt multiple invalid admissions with bad_id.
        let unauth = sign_envelope(&key, "alice", "other", b"x", bad_id, 500);
        prop_assert!(gate.admit(IngressPath::Local, &unauth, 500).is_err());

        let stale = sign_envelope(&key, "alice", "s", b"x", bad_id, 100);
        prop_assert!(gate.admit(IngressPath::Hosted, &stale, 500).is_err());

        // Gate state is completely unchanged.
        prop_assert_eq!(gate.admitted_count(), before_count);
        prop_assert!(!gate.is_admitted(&bad_id));
        for (id, digest) in &expected_digests {
            prop_assert_eq!(gate.admitted_digest(id), Some(digest));
        }
    }
}
