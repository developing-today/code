//! Defensive offline-replay verification tests for `id_sync::federation::slices::b32_ingest_gate` (#10233).
//!
//! Covers uniform enforcement across all 5 `IngressPath` variants, fail-closed
//! empty signer tables and `SignerMismatch` binding precedence, signature and
//! semantic digest/empty-field tamper rejection, per-scope authorization,
//! exact inclusive `FreshnessWindow` boundaries with saturating arithmetic, and
//! cross-path replay rejection preserving the originally admitted digest.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b32_ingest_gate::{
    Admission, Envelope, FreshnessWindow, IngestGate, IngressPath, RejectReason,
    SignerAuthorization, payload_digest, sign_envelope,
};

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn auth(identity: &str, sk: &SigningKey, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    }
}

fn default_window() -> FreshnessWindow {
    FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    }
}

#[test]
fn all_five_ingress_paths_enforce_identical_signature_and_admission_rules() {
    let sk = key(0x11);
    let mut gate = IngestGate::new(
        vec![auth("node-a", &sk, &["world.events"])],
        default_window(),
    );

    for (idx, path) in IngressPath::ALL.into_iter().enumerate() {
        let mut unsigned = sign_envelope(
            &sk,
            "node-a",
            "world.events",
            b"payload",
            [idx as u8; 32],
            1_000,
        );
        unsigned.signature = None;
        assert_eq!(
            gate.admit(path, &unsigned, 1_000),
            Err(RejectReason::Unsigned)
        );

        let signed = sign_envelope(
            &sk,
            "node-a",
            "world.events",
            b"payload",
            [0x80 + idx as u8; 32],
            1_000,
        );
        let adm = gate
            .admit(path, &signed, 1_000)
            .expect("valid envelope admitted");
        assert_eq!(
            adm,
            Admission {
                signer: "node-a".to_owned(),
                scope: "world.events".to_owned(),
                event_id: [0x80 + idx as u8; 32],
                path,
            }
        );
    }
    assert_eq!(gate.admitted_count(), IngressPath::ALL.len());
}

#[test]
fn empty_signer_table_and_signer_binding_mismatch_fail_closed() {
    let sk = key(0x21);
    let mut empty_gate = IngestGate::new(vec![], default_window());
    let env = sign_envelope(&sk, "node-a", "world.events", b"hello", [1u8; 32], 500);
    assert_eq!(
        empty_gate.admit(IngressPath::Local, &env, 500),
        Err(RejectReason::UnknownSigner)
    );
    assert_eq!(empty_gate.admitted_count(), 0);

    // Key bound to "node-a" presented as claimed signer "node-b" fails SignerMismatch.
    let mut gate = IngestGate::new(
        vec![auth("node-a", &sk, &["world.events"])],
        default_window(),
    );
    let spoofed = sign_envelope(&sk, "node-b", "world.events", b"hello", [2u8; 32], 500);
    assert_eq!(
        gate.admit(IngressPath::Remote, &spoofed, 500),
        Err(RejectReason::SignerMismatch {
            claimed: "node-b".to_owned(),
            bound_to: "node-a".to_owned(),
        })
    );
    assert_eq!(gate.admitted_count(), 0);
}

#[test]
fn signature_and_semantic_tamper_rejected_without_state_mutation() {
    let sk = key(0x31);
    let mut gate = IngestGate::new(
        vec![auth("node-a", &sk, &["world.events"])],
        default_window(),
    );

    // Mutating issued_at after signing invalidates signature.
    let mut bad_time = sign_envelope(&sk, "node-a", "world.events", b"ok", [3u8; 32], 1_000);
    bad_time.issued_at = 1_001;
    assert_eq!(
        gate.admit(IngressPath::Internal, &bad_time, 1_000),
        Err(RejectReason::InvalidSignature)
    );

    // Mutating payload bytes after signing keeps signature valid over preimage but fails SemanticInvalid.
    let mut bad_payload = sign_envelope(&sk, "node-a", "world.events", b"ok", [4u8; 32], 1_000);
    bad_payload.payload = b"tampered".to_vec();
    assert_eq!(
        gate.admit(IngressPath::Hosted, &bad_payload, 1_000),
        Err(RejectReason::SemanticInvalid)
    );

    // Signed empty payload fails SemanticInvalid.
    let empty_payload = sign_envelope(&sk, "node-a", "world.events", b"", [5u8; 32], 1_000);
    assert_eq!(
        gate.admit(IngressPath::Loopback, &empty_payload, 1_000),
        Err(RejectReason::SemanticInvalid)
    );

    // Signed empty scope fails SemanticInvalid.
    let empty_scope = sign_envelope(&sk, "node-a", "", b"ok", [6u8; 32], 1_000);
    assert_eq!(
        gate.admit(IngressPath::Local, &empty_scope, 1_000),
        Err(RejectReason::SemanticInvalid)
    );

    assert_eq!(gate.admitted_count(), 0);
}

#[test]
fn scope_authorization_enforced_per_signer() {
    let sk = key(0x41);
    let mut gate = IngestGate::new(vec![auth("node-a", &sk, &["scope.read"])], default_window());
    let env = sign_envelope(&sk, "node-a", "scope.admin", b"cmd", [7u8; 32], 1_000);

    assert_eq!(
        gate.admit(IngressPath::Remote, &env, 1_000),
        Err(RejectReason::NotAuthorized {
            scope: "scope.admin".to_owned(),
        })
    );
    assert!(!gate.is_admitted(&[7u8; 32]));
    assert_eq!(gate.admitted_count(), 0);
}

#[test]
fn freshness_window_exact_boundaries_saturating_math_and_skew_rejection() {
    let sk = key(0x51);
    let win = FreshnessWindow {
        max_age: 100,
        max_future_skew: 15,
    };
    assert!(win.is_within(u64::MAX, u64::MAX));
    assert!(win.is_within(1_000, 1_100));
    assert!(!win.is_within(1_000, 1_101));
    assert!(win.is_within(1_015, 1_000));
    assert!(!win.is_within(1_016, 1_000));

    let mut gate = IngestGate::new(vec![auth("node-a", &sk, &["sync"])], win);

    // Exact inclusive upper skew boundary (now + 15) succeeds.
    let at_skew = sign_envelope(&sk, "node-a", "sync", b"a", [10u8; 32], 1_015);
    assert!(gate.admit(IngressPath::Remote, &at_skew, 1_000).is_ok());

    // One second beyond max_future_skew fails FutureSkew.
    let over_skew = sign_envelope(&sk, "node-a", "sync", b"b", [11u8; 32], 1_016);
    let err_skew = gate
        .admit(IngressPath::Remote, &over_skew, 1_000)
        .expect_err("future skew rejected");
    assert_eq!(err_skew, RejectReason::FutureSkew);
    assert!(err_skew.is_freshness_error());

    // Exact inclusive max_age boundary (now == issued_at + 100) succeeds.
    let at_age = sign_envelope(&sk, "node-a", "sync", b"c", [12u8; 32], 900);
    assert!(gate.admit(IngressPath::Remote, &at_age, 1_000).is_ok());

    // One second older than max_age fails Stale.
    let too_old = sign_envelope(&sk, "node-a", "sync", b"d", [13u8; 32], 899);
    let err_stale = gate
        .admit(IngressPath::Remote, &too_old, 1_000)
        .expect_err("stale envelope rejected");
    assert_eq!(err_stale, RejectReason::Stale);
    assert!(err_stale.is_freshness_error());
}

#[test]
fn replay_rejected_across_ingress_paths_preserving_original_digest() {
    let sk = key(0x61);
    let mut gate = IngestGate::new(vec![auth("node-a", &sk, &["sync"])], default_window());
    let event_id = [0xEE; 32];

    let first = sign_envelope(&sk, "node-a", "sync", b"original-body", event_id, 2_000);
    let expected_digest = payload_digest(b"original-body");
    assert!(gate.admit(IngressPath::Local, &first, 2_000).is_ok());
    assert!(gate.is_admitted(&event_id));
    assert_eq!(gate.admitted_digest(&event_id), Some(&expected_digest));

    // Exact replay over a different ingress path is rejected with Replay.
    let err1 = gate
        .admit(IngressPath::Remote, &first, 2_005)
        .expect_err("exact replay rejected");
    assert_eq!(err1, RejectReason::Replay);
    assert!(err1.is_replay());

    // Re-signed equivocating payload reusing the same event_id is also rejected and cannot overwrite digest.
    let equivocating: Envelope =
        sign_envelope(&sk, "node-a", "sync", b"replaced-body", event_id, 2_010);
    assert_eq!(
        gate.admit(IngressPath::Hosted, &equivocating, 2_010),
        Err(RejectReason::Replay)
    );
    assert_eq!(gate.admitted_digest(&event_id), Some(&expected_digest));
    assert_eq!(gate.admitted_count(), 1);
}
