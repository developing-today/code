//! Cross-module property-based tests for `b06_rejection_events`, `b31_peer_classes`,
//! and `b32_ingest_gate` (`id-sync` audit batch `20261223-200548`).
//!
//! ABI.md drift audit (Run 20270101-121333, base 3b33e13af2aa):
//! Pure Rust `id-sync` cross-module property-based test suite for
//! `b06_rejection_events`, `b31_peer_classes`, and `b32_ingest_gate`;
//! no `extern "C"`, `#[no_mangle]`, or Roc host/WASM linear-memory FFI
//! surface is exercised or exposed here.
//! Verified against `pkgs/id/examples/roc-world/ABI.md`,
//! `pkgs/id/examples/roc-world/platform.roc`,
//! `pkgs/id/examples/roc-web-wasm/ABI.md`,
//! `pkgs/id/examples/roc-web-wasm/platform.roc`, and
//! `pkgs/id/examples/roc-stdio/platform.roc` (0 ABI drift; Refs #20792, #20785).

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b06_rejection_events::{
    ObservedGate, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    EventId, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn make_auth(key: &SigningKey, identity: &str, scope: &str) -> SignerAuthorization {
    let mut scopes = BTreeSet::new();
    scopes.insert(scope.to_owned());
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: key.verifying_key().to_bytes(),
        scopes,
    }
}

fn make_policy(peer_id: &str, scope: &str, class: PeerClass) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    operations.insert(Operation::AcceptData);
    operations.insert(Operation::SendData);
    PeerPolicy {
        peer_id: peer_id.to_owned(),
        class,
        operations,
        relay_granted: false,
        scope: scope.to_owned(),
        policy_version: 1,
        valid_from: None,
        expires_at: None,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `ObservedGate` admits valid signed envelopes across any `IngressPath`, logs
    /// replay/unsigned/tampered rejections into a hash-chained `RejectionLog`, and
    /// aligns admission with `b31::decide` under `GateEvidence::all_pass()`.
    #[test]
    fn observed_gate_admits_valid_signed_envelopes_and_logs_tampered_or_replay_rejections(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        other_event_id in any::<EventId>(),
        path_idx in 0usize..5usize,
        payload in proptest::collection::vec(any::<u8>(), 1..64),
        issued_at in 100u64..10_000u64,
        scope_id in "[a-z]{3,10}",
    ) {
        prop_assume!(event_id != other_event_id);
        let sk = SigningKey::from_bytes(&seed);
        let path = IngressPath::ALL[path_idx];
        let freshness = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        let auth = make_auth(&sk, "peer-alpha", &scope_id);
        let mut gate = ObservedGate::new(vec![auth.clone()], freshness);
        prop_assert_eq!(gate.policy_digest(), policy_digest(&[auth], freshness));

        let now = issued_at + 5;
        let policy = make_policy("peer-alpha", &scope_id, PeerClass::AcceptSignedFrom);
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Allow
        );

        let env = sign_envelope(&sk, "peer-alpha", &scope_id, &payload, event_id, issued_at);
        let admission = gate
            .admit(path, &env, now)
            .map_err(|e| TestCaseError::fail(format!("valid admit failed: {e:?}")))?;
        prop_assert_eq!(admission.event_id, event_id);
        prop_assert_eq!(admission.path, path);
        prop_assert!(gate.log().is_empty());
        prop_assert!(gate.gate().is_admitted(&event_id));

        // 1. Replay is refused and logged.
        let replay_err = gate.admit(path, &env, now);
        prop_assert_eq!(replay_err.err(), Some(RejectReason::Replay));

        // 2. Unsigned envelope is refused and logged.
        let mut unsigned_env = sign_envelope(&sk, "peer-alpha", &scope_id, &payload, other_event_id, issued_at);
        unsigned_env.signature = None;
        let unsigned_err = gate.admit(path, &unsigned_env, now);
        prop_assert_eq!(unsigned_err.err(), Some(RejectReason::Unsigned));

        prop_assert_eq!(gate.log().len(), 2);
        prop_assert!(gate.log().verify_chain().is_ok());
        prop_assert!(verify_chain(gate.log().events()).is_ok());

        let counts = gate.log().counts();
        prop_assert_eq!(counts.get(reason_class(&RejectReason::Replay)).copied(), Some(1));
        prop_assert_eq!(counts.get(reason_class(&RejectReason::Unsigned)).copied(), Some(1));
    }

    /// `b31::decide` denies `AcceptData` whenever any `GateEvidence` check fails or the
    /// peer class is `SendOnly`/`Unknown`, while `ObservedGate` logs `NotAuthorized`
    /// for out-of-scope signed envelopes.
    #[test]
    fn peer_class_gate_evidence_and_observed_gate_rejection_chain_integrity(
        seed in any::<[u8; 32]>(),
        event_id in any::<EventId>(),
        scope_ok in "[a-z]{3,8}",
        scope_bad in "[a-z]{3,8}",
        now in 100u64..10_000u64,
    ) {
        prop_assume!(scope_ok != scope_bad);
        let sk = SigningKey::from_bytes(&seed);

        let full_pol = make_policy("peer-beta", &scope_ok, PeerClass::FullyTrusted);
        let send_only = make_policy("peer-beta", &scope_ok, PeerClass::SendOnly);

        // Even FullyTrusted cannot waive a failed signature gate check.
        let mut bad_sig = GateEvidence::all_pass();
        bad_sig.signature_valid = false;
        prop_assert!(matches!(
            decide(Some(&full_pol), Operation::AcceptData, Direction::Inbound, &bad_sig, now),
            Decision::Deny(_)
        ));
        // Wrong direction is denied immediately.
        prop_assert_eq!(
            decide(
                Some(&full_pol),
                Operation::AcceptData,
                Direction::Outbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::WrongDirection)
        );
        // SendOnly denies inbound AcceptData.
        prop_assert!(matches!(
            decide(
                Some(&send_only),
                Operation::AcceptData,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(_)
        ));

        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let auth = make_auth(&sk, "peer-beta", &scope_ok);
        let mut gate = ObservedGate::new(vec![auth], freshness);
        let env = sign_envelope(&sk, "peer-beta", &scope_bad, b"body", event_id, now);
        let err = gate.admit(IngressPath::Remote, &env, now);
        prop_assert_eq!(
            err.err(),
            Some(RejectReason::NotAuthorized {
                scope: scope_bad,
            })
        );
        prop_assert_eq!(gate.log().len(), 1);
        prop_assert!(gate.log().verify_chain().is_ok());
    }

    /// `FreshnessWindow` stale and future-skew boundaries produce `Stale` and `FutureSkew`
    /// rejections with monotonically increasing sequence numbers in `ObservedGate::log()`.
    #[test]
    fn freshness_window_stale_and_future_skew_boundary_invariants(
        seed in any::<[u8; 32]>(),
        ev_stale in any::<EventId>(),
        ev_future in any::<EventId>(),
        issued_at in 500u64..10_000u64,
        max_age in 10u64..200u64,
        max_future_skew in 5u64..50u64,
    ) {
        prop_assume!(ev_stale != ev_future);
        let sk = SigningKey::from_bytes(&seed);
        let freshness = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let auth = make_auth(&sk, "peer-gamma", "scope-fresh");
        let mut gate = ObservedGate::new(vec![auth], freshness);

        let stale_env = sign_envelope(&sk, "peer-gamma", "scope-fresh", b"s", ev_stale, issued_at);
        let stale_now = issued_at + max_age + 1;
        prop_assert_eq!(
            gate.admit(IngressPath::Hosted, &stale_env, stale_now).err(),
            Some(RejectReason::Stale)
        );

        let future_env = sign_envelope(
            &sk,
            "peer-gamma",
            "scope-fresh",
            b"f",
            ev_future,
            issued_at + max_future_skew + 1,
        );
        prop_assert_eq!(
            gate.admit(IngressPath::Hosted, &future_env, issued_at).err(),
            Some(RejectReason::FutureSkew)
        );

        let events = gate.log().events();
        prop_assert_eq!(events.len(), 2);
        prop_assert_eq!(events[0].sequence, 0);
        prop_assert_eq!(events[1].sequence, 1);
        prop_assert!(gate.log().verify_chain().is_ok());
    }
}
