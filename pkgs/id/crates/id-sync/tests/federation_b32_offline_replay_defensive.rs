//! Defensive offline-replay rejection tests for B32 universal ingest gate
//! (`pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs`, #10233).
//!
//! Verifies ingress-path parity across all 5 `IngressPath` variants, Ed25519
//! scalar malleability rejection, payload-digest tamper detection, exact
//! freshness/future-skew/`u64::MAX` boundaries, and replay/equivocation guards.
//!
//! ABI drift-audit boundary (`Refs #20792`, `Refs #20785`): this Rust
//! integration test suite exercises in-process B32 universal ingest gate
//! replay/equivocation guards
//! (`pkgs/id/crates/id-sync/src/federation/slices/b32_ingest_gate.rs`) with
//! zero `extern "C"`, `#[no_mangle]`, or `roc_fx_*` FFI exports; Roc host ABI
//! contracts remain governed by `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../src/federation/slices/b32_ingest_gate.rs"]
mod b32_ingest_gate;

use std::collections::BTreeSet;

use b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use ed25519_dalek::SigningKey;

fn key_from_seed(seed: u8) -> SigningKey {
    let mut bytes = [0u8; 32];
    bytes[0] = seed.wrapping_mul(29).wrapping_add(5);
    bytes[1] = seed;
    bytes[31] = seed ^ 0x3C;
    SigningKey::from_bytes(&bytes)
}

fn gate_for(sk: &SigningKey, signer: &str, scopes: &[&str], window: FreshnessWindow) -> IngestGate {
    let auth = SignerAuthorization {
        identity: signer.to_owned(),
        verifying_key: sk.verifying_key().to_bytes(),
        scopes: scopes
            .iter()
            .map(|s| (*s).to_owned())
            .collect::<BTreeSet<_>>(),
    };
    IngestGate::new(vec![auth], window)
}

#[test]
fn all_ingress_paths_reject_unsigned_malleable_tampered_and_unauthorized_envelopes() {
    let sk = key_from_seed(1);
    let other = key_from_seed(2);
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    };

    for path in IngressPath::ALL {
        let mut gate = gate_for(&sk, "peer:alice", &["scope:sync"], window);
        let base = sign_envelope(
            &sk,
            "peer:alice",
            "scope:sync",
            b"payload",
            [1u8; 32],
            1_000,
        );

        // 1. Unsigned envelope fails closed.
        let mut unsigned = base.clone();
        unsigned.signature = None;
        assert_eq!(
            gate.admit(path, &unsigned, 1_000),
            Err(RejectReason::Unsigned)
        );

        // 2. Unknown signer key fails closed before signature check.
        let unknown = sign_envelope(
            &other,
            "peer:alice",
            "scope:sync",
            b"payload",
            [2u8; 32],
            1_000,
        );
        assert_eq!(
            gate.admit(path, &unknown, 1_000),
            Err(RejectReason::UnknownSigner)
        );

        // 3. Signer mismatch fails closed as identity failure.
        let mut mismatched = base.clone();
        mismatched.signer = "peer:bob".to_owned();
        assert_eq!(
            gate.admit(path, &mismatched, 1_000),
            Err(RejectReason::SignerMismatch {
                claimed: "peer:bob".to_owned(),
                bound_to: "peer:alice".to_owned(),
            })
        );

        // 4. Non-canonical Ed25519 scalar s >= L is rejected by verify_strict.
        let mut malleable = base.clone();
        if let Some(sig) = &mut malleable.signature {
            sig[32..64].fill(0xFF);
        }
        assert_eq!(
            gate.admit(path, &malleable, 1_000),
            Err(RejectReason::InvalidSignature)
        );

        // 5. Payload byte tampering (digest mismatch) is rejected as SemanticInvalid.
        let mut tampered = base.clone();
        tampered.payload = b"mutated".to_vec();
        assert_eq!(
            gate.admit(path, &tampered, 1_000),
            Err(RejectReason::SemanticInvalid)
        );

        // 6. Unauthorized scope is rejected as NotAuthorized.
        let wrong_scope = sign_envelope(
            &sk,
            "peer:alice",
            "scope:admin",
            b"payload",
            [3u8; 32],
            1_000,
        );
        assert_eq!(
            gate.admit(path, &wrong_scope, 1_000),
            Err(RejectReason::NotAuthorized {
                scope: "scope:admin".to_owned(),
            })
        );

        // Atomicity: none of the rejected envelopes mutated the admitted ledger.
        assert_eq!(gate.admitted_count(), 0);
        assert!(!gate.is_admitted(&base.event_id));
    }
}

#[test]
fn freshness_future_skew_and_u64_max_boundaries_enforce_exact_window() {
    let sk = key_from_seed(7);
    let window = FreshnessWindow {
        max_age: 100,
        max_future_skew: 15,
    };
    let mut gate = gate_for(&sk, "peer:alice", &["scope:sync"], window);

    // Exact future-skew boundary (issued_at == now + max_future_skew) is admitted.
    let at_skew = sign_envelope(&sk, "peer:alice", "scope:sync", b"ok", [10u8; 32], 1_015);
    assert!(gate.admit(IngressPath::Remote, &at_skew, 1_000).is_ok());

    // One second past future-skew boundary is rejected.
    let past_skew = sign_envelope(
        &sk,
        "peer:alice",
        "scope:sync",
        b"too-new",
        [11u8; 32],
        1_016,
    );
    assert_eq!(
        gate.admit(IngressPath::Remote, &past_skew, 1_000),
        Err(RejectReason::FutureSkew)
    );

    // Exact staleness boundary (now == issued_at + max_age) is admitted.
    let at_age = sign_envelope(&sk, "peer:alice", "scope:sync", b"ok-age", [12u8; 32], 900);
    assert!(gate.admit(IngressPath::Remote, &at_age, 1_000).is_ok());

    // One second past staleness boundary is rejected.
    let too_old = sign_envelope(&sk, "peer:alice", "scope:sync", b"old", [13u8; 32], 899);
    assert_eq!(
        gate.admit(IngressPath::Remote, &too_old, 1_000),
        Err(RejectReason::Stale)
    );

    // u64::MAX saturation does not overflow or panic.
    let at_max = sign_envelope(
        &sk,
        "peer:alice",
        "scope:sync",
        b"max",
        [14u8; 32],
        u64::MAX,
    );
    assert!(gate.admit(IngressPath::Local, &at_max, u64::MAX).is_ok());
}

#[test]
fn replay_and_resigned_payload_equivocation_on_same_event_id_are_rejected() {
    let sk = key_from_seed(19);
    let window = FreshnessWindow {
        max_age: 60,
        max_future_skew: 10,
    };
    let mut gate = gate_for(&sk, "peer:alice", &["scope:sync"], window);

    let event_id = [42u8; 32];
    let first = sign_envelope(
        &sk,
        "peer:alice",
        "scope:sync",
        b"original",
        event_id,
        2_000,
    );
    assert!(gate.admit(IngressPath::Local, &first, 2_000).is_ok());

    // Exact replay over a different ingress path is rejected as Replay.
    assert_eq!(
        gate.admit(IngressPath::Remote, &first, 2_005),
        Err(RejectReason::Replay)
    );

    // Re-signed equivocation with different payload bytes but the same event_id
    // is also rejected as Replay while inside the freshness window.
    let equivocating = sign_envelope(
        &sk,
        "peer:alice",
        "scope:sync",
        b"replaced",
        event_id,
        2_005,
    );
    assert_eq!(
        gate.admit(IngressPath::Hosted, &equivocating, 2_005),
        Err(RejectReason::Replay)
    );
    assert_eq!(gate.admitted_count(), 1);
}
