//! Defensive offline-replay verification tests for
//! `id_sync::federation::slices::b32_ingest_gate` (#10233).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

use std::collections::BTreeSet;

use b32_ingest_gate::{
    Admission, EventId, FreshnessWindow, IngestGate, IngressPath, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
};
use ed25519_dalek::SigningKey;

fn signer_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn auth(identity: &str, key: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn event_id(tag: u8) -> EventId {
    [tag; 32]
}

fn default_window() -> FreshnessWindow {
    FreshnessWindow {
        max_age: 60,
        max_future_skew: 5,
    }
}

#[test]
fn universal_no_exemption_across_all_ingress_paths() {
    let alice_key = signer_key(1);
    let rogue_key = signer_key(2);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a"])],
        default_window(),
    );

    for path in IngressPath::ALL {
        let mut unsigned = sign_envelope(&alice_key, "alice", "world/a", b"ok", event_id(1), 100);
        unsigned.signature = None;
        assert_eq!(
            gate.admit(path, &unsigned, 100),
            Err(RejectReason::Unsigned)
        );

        let unknown = sign_envelope(&rogue_key, "rogue", "world/a", b"ok", event_id(2), 100);
        assert_eq!(
            gate.admit(path, &unknown, 100),
            Err(RejectReason::UnknownSigner)
        );

        let mismatched = sign_envelope(&alice_key, "bob", "world/a", b"ok", event_id(3), 100);
        assert_eq!(
            gate.admit(path, &mismatched, 100),
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );
    }
    assert_eq!(gate.admitted_count(), 0);
}

#[test]
fn preimage_binding_and_semantic_validation_reject_post_sign_tampering() {
    let alice_key = signer_key(10);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a", "world/b"])],
        default_window(),
    );

    let base = sign_envelope(
        &alice_key,
        "alice",
        "world/a",
        b"payload",
        event_id(10),
        100,
    );

    // Mutating scope, event_id, issued_at, or payload_digest invalidates signature.
    let mut bad_scope = base.clone();
    bad_scope.scope = "world/b".to_owned();
    assert_eq!(
        gate.admit(IngressPath::Remote, &bad_scope, 100),
        Err(RejectReason::InvalidSignature)
    );

    let mut bad_event_id = base.clone();
    bad_event_id.event_id = event_id(11);
    assert_eq!(
        gate.admit(IngressPath::Remote, &bad_event_id, 100),
        Err(RejectReason::InvalidSignature)
    );

    let mut bad_issued_at = base.clone();
    bad_issued_at.issued_at = 101;
    assert_eq!(
        gate.admit(IngressPath::Remote, &bad_issued_at, 100),
        Err(RejectReason::InvalidSignature)
    );

    let mut bad_digest = base.clone();
    bad_digest.payload_digest[0] ^= 0xFF;
    assert_eq!(
        gate.admit(IngressPath::Remote, &bad_digest, 100),
        Err(RejectReason::InvalidSignature)
    );

    // Mutating payload bytes while keeping signed payload_digest -> SemanticInvalid.
    let mut swapped_payload = base.clone();
    swapped_payload.payload = b"tampered".to_vec();
    assert_eq!(
        gate.admit(IngressPath::Remote, &swapped_payload, 100),
        Err(RejectReason::SemanticInvalid)
    );

    // Freshly signed empty payload or empty scope -> SemanticInvalid.
    let empty_payload = sign_envelope(&alice_key, "alice", "world/a", b"", event_id(12), 100);
    assert_eq!(
        gate.admit(IngressPath::Local, &empty_payload, 100),
        Err(RejectReason::SemanticInvalid)
    );

    let empty_scope = sign_envelope(&alice_key, "alice", "", b"data", event_id(13), 100);
    assert_eq!(
        gate.admit(IngressPath::Local, &empty_scope, 100),
        Err(RejectReason::SemanticInvalid)
    );
    assert_eq!(gate.admitted_count(), 0);
}

#[test]
fn stage_precedence_and_scope_authorization_fail_closed() {
    let alice_key = signer_key(20);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a"])],
        default_window(),
    );

    // Valid signature + semantic payload, but unauthorized scope (even if also stale):
    // Stage 5 (NotAuthorized) must fire before Stage 6 (Stale).
    let unauth_and_stale = sign_envelope(
        &alice_key,
        "alice",
        "world/forbidden",
        b"data",
        event_id(20),
        10,
    );
    assert_eq!(
        gate.admit(IngressPath::Internal, &unauth_and_stale, 500),
        Err(RejectReason::NotAuthorized {
            scope: "world/forbidden".to_owned(),
        })
    );

    // Empty scope + unauthorized scope: Stage 4 (SemanticInvalid) fires before Stage 5.
    let empty_scope = sign_envelope(&alice_key, "alice", "", b"data", event_id(21), 100);
    assert_eq!(
        gate.admit(IngressPath::Internal, &empty_scope, 100),
        Err(RejectReason::SemanticInvalid)
    );
}

#[test]
fn freshness_window_boundaries_and_saturating_overflow_safety() {
    let alice_key = signer_key(30);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a"])],
        default_window(),
    );

    // Exact future-skew boundary accepted; +1 rejected as FutureSkew.
    let at_future_edge = sign_envelope(&alice_key, "alice", "world/a", b"f1", event_id(30), 105);
    assert!(
        gate.admit(IngressPath::Remote, &at_future_edge, 100)
            .is_ok()
    );

    let past_future_edge = sign_envelope(&alice_key, "alice", "world/a", b"f2", event_id(31), 106);
    assert_eq!(
        gate.admit(IngressPath::Remote, &past_future_edge, 100),
        Err(RejectReason::FutureSkew)
    );

    // Exact max-age boundary accepted; +1 rejected as Stale.
    let at_age_edge = sign_envelope(&alice_key, "alice", "world/a", b"a1", event_id(32), 100);
    assert!(gate.admit(IngressPath::Remote, &at_age_edge, 160).is_ok());

    let past_age_edge = sign_envelope(&alice_key, "alice", "world/a", b"a2", event_id(33), 100);
    assert_eq!(
        gate.admit(IngressPath::Remote, &past_age_edge, 161),
        Err(RejectReason::Stale)
    );

    // Saturating u64::MAX arithmetic must not overflow or panic.
    let at_max = sign_envelope(
        &alice_key,
        "alice",
        "world/a",
        b"max",
        event_id(34),
        u64::MAX,
    );
    assert!(gate.admit(IngressPath::Hosted, &at_max, u64::MAX).is_ok());
}

#[test]
fn cross_path_replay_and_equivocating_payload_re_sign_are_refused() {
    let alice_key = signer_key(40);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a"])],
        default_window(),
    );

    let id = event_id(40);
    let first = sign_envelope(&alice_key, "alice", "world/a", b"original", id, 100);
    let admitted = gate
        .admit(IngressPath::Local, &first, 100)
        .expect("initial admission");
    assert_eq!(
        admitted,
        Admission {
            signer: "alice".to_owned(),
            scope: "world/a".to_owned(),
            event_id: id,
            path: IngressPath::Local,
        }
    );

    // Replaying identical envelope across all remaining paths must fail with Replay.
    for path in [
        IngressPath::Loopback,
        IngressPath::Internal,
        IngressPath::Hosted,
        IngressPath::Remote,
    ] {
        assert_eq!(gate.admit(path, &first, 105), Err(RejectReason::Replay));
    }

    // Re-signing a different payload under the same event_id must also fail with Replay
    // and preserve the original admitted payload digest.
    let equivocation = sign_envelope(&alice_key, "alice", "world/a", b"conflicting", id, 102);
    assert_eq!(
        gate.admit(IngressPath::Remote, &equivocation, 105),
        Err(RejectReason::Replay)
    );
    assert_eq!(
        gate.admitted_digest(&id),
        Some(&payload_digest(b"original"))
    );
    assert_eq!(gate.admitted_count(), 1);
}

#[test]
fn all_or_nothing_refusal_preserves_event_id_for_subsequent_valid_admission() {
    let alice_key = signer_key(50);
    let mut gate = IngestGate::new(
        vec![auth("alice", &alice_key, &["world/a"])],
        default_window(),
    );
    let id = event_id(50);

    // Try unsigned, stale, and tampered envelopes carrying the same event_id.
    let mut unsigned = sign_envelope(&alice_key, "alice", "world/a", b"v1", id, 100);
    unsigned.signature = None;
    assert_eq!(
        gate.admit(IngressPath::Remote, &unsigned, 100),
        Err(RejectReason::Unsigned)
    );

    let stale = sign_envelope(&alice_key, "alice", "world/a", b"v1", id, 10);
    assert_eq!(
        gate.admit(IngressPath::Remote, &stale, 200),
        Err(RejectReason::Stale)
    );
    assert!(!gate.is_admitted(&id));
    assert_eq!(gate.admitted_count(), 0);

    // A subsequent valid, fresh envelope with that event_id must succeed once.
    let valid = sign_envelope(&alice_key, "alice", "world/a", b"v1", id, 200);
    assert!(gate.admit(IngressPath::Loopback, &valid, 200).is_ok());
    assert!(gate.is_admitted(&id));
    assert_eq!(gate.admitted_count(), 1);
}
