//! Defensive offline-replay verification and tamper-rejection tests for
//! `id_sync::federation::slices::b32_ingest_gate` (Refs #10233, #4406, #9110).
//!
//! Covers:
//! - Uniform enforcement across all 5 `IngressPath` variants (no local/loopback
//!   or internal bypass).
//! - Ordered fail-closed rejection: `Unsigned` -> `UnknownSigner` ->
//!   `SignerMismatch` -> `InvalidSignature` -> `SemanticInvalid` ->
//!   `NotAuthorized` -> `FutureSkew` / `Stale` -> `Replay`.
//! - Cross-path replay rejection (admitted on `Local`, replayed on `Remote` or
//!   `Hosted` with same `event_id` is rejected as `Replay` without mutating
//!   `admitted_count` or `admitted_digest`).
//! - Preimage domain separation and length-prefixed field binding preventing
//!   field-concatenation smuggling across `signer`/`scope` boundaries.
//! - Saturating freshness-window boundaries around `0` and `u64::MAX`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, payload_digest,
    sign_envelope,
};

fn key(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(29).wrapping_add(5);
    bytes[1] = seed;
    bytes[31] = seed ^ 0xC3;
    SigningKey::from_bytes(&bytes)
}

fn auth(identity: &str, signing_key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

#[test]
fn every_ingress_path_enforces_identical_fail_closed_checks_without_mutation() {
    let alice = key(1);
    let bob = key(2);
    let unknown = key(3);
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 5,
    };

    for path in IngressPath::ALL {
        let mut gate = IngestGate::new(
            vec![
                auth("alice", &alice, &["world.alpha"]),
                auth("bob", &bob, &["world.beta"]),
            ],
            window,
        );
        let now = 1_000;
        let eid = [0x11; 32];

        // 1. Unsigned envelope is refused on every path (including Local and Loopback).
        let mut unsigned = sign_envelope(&alice, "alice", "world.alpha", b"hello", eid, now);
        unsigned.signature = None;
        assert_eq!(
            gate.admit(path, &unsigned, now),
            Err(RejectReason::Unsigned)
        );
        assert_eq!(gate.admitted_count(), 0);

        // 2. Unknown signer fails closed before signature verification.
        let from_unknown = sign_envelope(&unknown, "unknown", "world.alpha", b"hello", eid, now);
        assert_eq!(
            gate.admit(path, &from_unknown, now),
            Err(RejectReason::UnknownSigner)
        );
        assert_eq!(gate.admitted_count(), 0);

        // 3. Key bound to alice claiming bob fails SignerMismatch.
        let spoofed_id = sign_envelope(&alice, "bob", "world.alpha", b"hello", eid, now);
        assert_eq!(
            gate.admit(path, &spoofed_id, now),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );
        assert_eq!(gate.admitted_count(), 0);

        // 4. Tampered signature fails InvalidSignature.
        let mut bad_sig = sign_envelope(&alice, "alice", "world.alpha", b"hello", eid, now);
        bad_sig.signature.as_mut().unwrap()[0] ^= 0x01;
        assert_eq!(
            gate.admit(path, &bad_sig, now),
            Err(RejectReason::InvalidSignature)
        );
        assert_eq!(gate.admitted_count(), 0);

        // 5. Payload mutated after signing (without changing signed digest) fails SemanticInvalid.
        let mut bad_payload = sign_envelope(&alice, "alice", "world.alpha", b"hello", eid, now);
        bad_payload.payload = b"tampered".to_vec();
        assert_eq!(
            gate.admit(path, &bad_payload, now),
            Err(RejectReason::SemanticInvalid)
        );
        assert_eq!(gate.admitted_count(), 0);

        // 6. Empty payload fails SemanticInvalid even when validly signed.
        let empty_payload = sign_envelope(&alice, "alice", "world.alpha", b"", eid, now);
        assert_eq!(
            gate.admit(path, &empty_payload, now),
            Err(RejectReason::SemanticInvalid)
        );

        // 7. Unauthorized scope fails NotAuthorized.
        let wrong_scope = sign_envelope(&alice, "alice", "world.beta", b"hello", eid, now);
        assert_eq!(
            gate.admit(path, &wrong_scope, now),
            Err(RejectReason::NotAuthorized {
                scope: "world.beta".to_owned(),
            })
        );

        // 8. Future skew and staleness fail closed.
        let too_future = sign_envelope(&alice, "alice", "world.alpha", b"hello", eid, now + 6);
        assert_eq!(
            gate.admit(path, &too_future, now),
            Err(RejectReason::FutureSkew)
        );
        let too_old = sign_envelope(&alice, "alice", "world.alpha", b"hello", eid, now - 61);
        assert_eq!(gate.admit(path, &too_old, now), Err(RejectReason::Stale));
        assert_eq!(gate.admitted_count(), 0);
    }
}

#[test]
fn cross_path_replay_and_re_signed_same_event_id_are_rejected() {
    let alice = key(10);
    let bob = key(11);
    let window = FreshnessWindow {
        max_age: 120,
        max_future_skew: 10,
    };
    let mut gate = IngestGate::new(
        vec![
            auth("alice", &alice, &["world.shared"]),
            auth("bob", &bob, &["world.shared"]),
        ],
        window,
    );
    let now = 5_000;
    let eid = [0x42; 32];
    let env_a = sign_envelope(&alice, "alice", "world.shared", b"payload-v1", eid, now);

    // Admit via Local.
    let admission = gate.admit(IngressPath::Local, &env_a, now).unwrap();
    assert_eq!(admission.path, IngressPath::Local);
    assert_eq!(admission.event_id, eid);
    assert!(gate.is_admitted(&eid));
    assert_eq!(
        gate.admitted_digest(&eid),
        Some(&payload_digest(b"payload-v1"))
    );

    // Replaying the exact envelope on every other ingress path returns Replay.
    for path in IngressPath::ALL {
        let err = gate.admit(path, &env_a, now + 1).unwrap_err();
        assert!(err.is_replay(), "expected Replay on {path:?}, got {err:?}");
    }

    // Even a different authorized signer attempting to reuse the same event_id with a new
    // payload is rejected as Replay and never overwrites the recorded digest.
    let env_b = sign_envelope(&bob, "bob", "world.shared", b"payload-v2", eid, now + 2);
    assert_eq!(
        gate.admit(IngressPath::Remote, &env_b, now + 2),
        Err(RejectReason::Replay)
    );
    assert_eq!(gate.admitted_count(), 1);
    assert_eq!(
        gate.admitted_digest(&eid),
        Some(&payload_digest(b"payload-v1"))
    );
}

#[test]
fn preimage_length_prefixing_prevents_boundary_smuggling_and_freshness_saturates() {
    let k = key(20);
    let eid = [0x77; 32];
    // "ab" + "c" vs "a" + "bc" must never share a preimage.
    let e1 = sign_envelope(&k, "ab", "c", b"msg", eid, 100);
    let e2 = sign_envelope(&k, "a", "bc", b"msg", eid, 100);
    assert_ne!(e1.preimage(), e2.preimage());

    // Mutating issued_at invalidates the signature because issued_at is bound into preimage.
    let mut shifted = e1.clone();
    shifted.issued_at = 101;
    let mut gate = IngestGate::new(
        vec![auth("ab", &k, &["c"])],
        FreshnessWindow {
            max_age: 60,
            max_future_skew: 5,
        },
    );
    assert_eq!(
        gate.admit(IngressPath::Remote, &shifted, 100),
        Err(RejectReason::InvalidSignature)
    );

    // Saturating freshness arithmetic at u64::MAX does not panic or wrap around.
    let win = FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    };
    assert!(win.is_within(u64::MAX, u64::MAX));
    assert!(win.is_within(u64::MAX - 60, u64::MAX));
    assert!(!win.is_within(u64::MAX - 61, u64::MAX));
    assert!(win.is_within(0, 60));
    assert!(!win.is_within(0, 61));
}
