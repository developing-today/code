//! Property-based tests for `federation::slices::b32_ingest_gate`.
//!
//! Covers path invariance across all 5 `IngressPath::ALL` variants (no local
//! or loopback bypass), exact freshness window boundaries including `u64::MAX`
//! saturating overflow safety, strict 6-stage rejection precedence
//! (`Unsigned` -> `UnknownSigner` -> `SignerMismatch` -> `InvalidSignature`
//! -> `SemanticInvalid` -> `NotAuthorized` -> `FutureSkew`/`Stale` -> `Replay`),
//! preimage tamper sensitivity, and zero-state-mutation on any refusal.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
#[allow(dead_code)]
mod b32_ingest_gate;

use std::collections::BTreeSet;

use b32_ingest_gate::{
    Admission, FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization,
    sign_envelope,
};
use ed25519_dalek::SigningKey;
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn scope_set(scopes: &[&str]) -> BTreeSet<String> {
    scopes.iter().map(|s| (*s).to_owned()).collect()
}

fn path_strategy() -> impl Strategy<Value = IngressPath> {
    prop::sample::select(IngressPath::ALL.to_vec())
}

fn auth_for(identity: &str, sk: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scope_set(scopes),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn admit_is_path_invariant_and_blocks_cross_path_replay(
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=128),
        seed in 1u8..=200u8,
        issued_at in 1000u64..100_000u64,
        replay_path in path_strategy(),
    ) {
        let sk = signing_key(seed);
        let env = sign_envelope(&sk, "alice", "world/main", &payload, event_id, issued_at);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };

        for path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![auth_for("alice", &sk, &["world/main"])], window);
            let admitted = gate.admit(path, &env, issued_at).unwrap();
            prop_assert_eq!(
                admitted,
                Admission {
                    signer: String::from("alice"),
                    scope: String::from("world/main"),
                    event_id,
                    path,
                }
            );
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_count(), 1);

            // Replaying the same event_id on any path (including Local) is refused.
            prop_assert_eq!(
                gate.admit(replay_path, &env, issued_at),
                Err(RejectReason::Replay)
            );
            prop_assert_eq!(gate.admitted_count(), 1);
        }
    }

    #[test]
    fn freshness_boundaries_and_overflow_safety(
        issued_at in 1000u64..1_000_000u64,
        max_age in 0u64..10_000u64,
        max_future_skew in 0u64..10_000u64,
        path in path_strategy(),
    ) {
        let sk = signing_key(77);
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let env = sign_envelope(&sk, "alice", "s", b"data", [1u8; 32], issued_at);

        // Exact stale boundary: now == issued_at + max_age is accepted.
        let mut gate_ok_stale = IngestGate::new(vec![auth_for("alice", &sk, &["s"])], window);
        prop_assert!(gate_ok_stale.admit(path, &env, issued_at + max_age).is_ok());

        // One second past stale boundary is Stale.
        let mut gate_stale = IngestGate::new(vec![auth_for("alice", &sk, &["s"])], window);
        prop_assert_eq!(
            gate_stale.admit(path, &env, issued_at + max_age + 1),
            Err(RejectReason::Stale)
        );
        prop_assert_eq!(gate_stale.admitted_count(), 0);

        // Exact future-skew boundary: now + max_future_skew == issued_at is accepted.
        if let Some(now_at_skew) = issued_at.checked_sub(max_future_skew) {
            let mut gate_ok_skew = IngestGate::new(vec![auth_for("alice", &sk, &["s"])], window);
            prop_assert!(gate_ok_skew.admit(path, &env, now_at_skew).is_ok());

            if let Some(now_past_skew) = now_at_skew.checked_sub(1) {
                let mut gate_skew = IngestGate::new(vec![auth_for("alice", &sk, &["s"])], window);
                prop_assert_eq!(
                    gate_skew.admit(path, &env, now_past_skew),
                    Err(RejectReason::FutureSkew)
                );
                prop_assert_eq!(gate_skew.admitted_count(), 0);
            }
        }

        // Saturating arithmetic at u64::MAX must never panic.
        let extreme_window = FreshnessWindow {
            max_age: u64::MAX,
            max_future_skew: u64::MAX,
        };
        let mut gate_max = IngestGate::new(vec![auth_for("alice", &sk, &["s"])], extreme_window);
        prop_assert!(gate_max.admit(path, &env, u64::MAX).is_ok());
    }

    #[test]
    fn six_stage_rejection_precedence_and_zero_state_mutation(
        event_id in prop::array::uniform32(any::<u8>()),
        path in path_strategy(),
        flip_idx in 0usize..64usize,
        flip_mask in 1u8..=255u8,
    ) {
        let sk_alice = signing_key(12);
        let sk_unknown = signing_key(99);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };
        let mut gate = IngestGate::new(vec![auth_for("alice", &sk_alice, &["allowed"])], window);

        // Stage 1: Unsigned wins over unknown signer / stale time / empty payload.
        let mut unsigned = sign_envelope(&sk_unknown, "ghost", "", b"", event_id, 0);
        unsigned.signature = None;
        prop_assert_eq!(gate.admit(path, &unsigned, 99_999), Err(RejectReason::Unsigned));

        // Stage 2a: UnknownSigner wins over bad signature.
        let mut unknown = sign_envelope(&sk_unknown, "ghost", "allowed", b"ok", event_id, 1000);
        unknown.signature.as_mut().unwrap()[flip_idx] ^= flip_mask;
        prop_assert_eq!(gate.admit(path, &unknown, 1000), Err(RejectReason::UnknownSigner));

        // Stage 2b: SignerMismatch wins over bad signature.
        let mut mismatch = sign_envelope(&sk_alice, "impostor", "allowed", b"ok", event_id, 1000);
        mismatch.signature.as_mut().unwrap()[flip_idx] ^= flip_mask;
        prop_assert_eq!(
            gate.admit(path, &mismatch, 1000),
            Err(RejectReason::SignerMismatch {
                claimed: String::from("impostor"),
                bound_to: String::from("alice"),
            })
        );

        // Stage 3: InvalidSignature wins over semantic invalid (empty payload).
        let mut bad_sig = sign_envelope(&sk_alice, "alice", "allowed", b"", event_id, 1000);
        bad_sig.signature.as_mut().unwrap()[flip_idx] ^= flip_mask;
        prop_assert_eq!(gate.admit(path, &bad_sig, 1000), Err(RejectReason::InvalidSignature));

        // Stage 4: SemanticInvalid (empty payload, empty scope, or payload/digest mismatch).
        let empty_payload = sign_envelope(&sk_alice, "alice", "allowed", b"", event_id, 1000);
        prop_assert_eq!(gate.admit(path, &empty_payload, 1000), Err(RejectReason::SemanticInvalid));

        let empty_scope = sign_envelope(&sk_alice, "alice", "", b"ok", event_id, 1000);
        prop_assert_eq!(gate.admit(path, &empty_scope, 1000), Err(RejectReason::SemanticInvalid));

        let mut tampered_payload = sign_envelope(&sk_alice, "alice", "allowed", b"ok", event_id, 1000);
        tampered_payload.payload.push(0xFF);
        prop_assert_eq!(gate.admit(path, &tampered_payload, 1000), Err(RejectReason::SemanticInvalid));

        // Stage 5: NotAuthorized wins over Stale.
        let unauth = sign_envelope(&sk_alice, "alice", "forbidden", b"ok", event_id, 0);
        prop_assert_eq!(
            gate.admit(path, &unauth, 99_999),
            Err(RejectReason::NotAuthorized {
                scope: String::from("forbidden"),
            })
        );

        // None of the refused envelopes mutated gate state.
        prop_assert_eq!(gate.admitted_count(), 0);
        prop_assert!(!gate.is_admitted(&event_id));
    }

    #[test]
    fn preimage_field_mutation_invalidates_signature(
        event_id in prop::array::uniform32(any::<u8>()),
        payload in prop::collection::vec(any::<u8>(), 1..=64),
        issued_at in 1000u64..50_000u64,
        path in path_strategy(),
    ) {
        let sk = signing_key(55);
        let window = FreshnessWindow {
            max_age: 600,
            max_future_skew: 30,
        };
        let base = sign_envelope(&sk, "alice", "allowed", &payload, event_id, issued_at);
        let mut gate = IngestGate::new(vec![auth_for("alice", &sk, &["allowed", "other"])], window);

        let mut mod_scope = base.clone();
        mod_scope.scope = String::from("other");
        prop_assert_eq!(gate.admit(path, &mod_scope, issued_at), Err(RejectReason::InvalidSignature));

        let mut mod_id = base.clone();
        mod_id.event_id[0] ^= 1;
        prop_assert_eq!(gate.admit(path, &mod_id, issued_at), Err(RejectReason::InvalidSignature));

        let mut mod_time = base.clone();
        mod_time.issued_at = issued_at.wrapping_add(1);
        prop_assert_eq!(gate.admit(path, &mod_time, issued_at), Err(RejectReason::InvalidSignature));

        let mut mod_digest = base;
        mod_digest.payload_digest[0] ^= 1;
        prop_assert_eq!(gate.admit(path, &mod_digest, issued_at), Err(RejectReason::InvalidSignature));

        prop_assert_eq!(gate.admitted_count(), 0);
    }
}
