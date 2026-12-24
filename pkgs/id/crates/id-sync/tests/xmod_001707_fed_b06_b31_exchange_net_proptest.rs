//! Cross-module property-based tests coupling:
//! - `id_sync::federation::slices::b06_rejection_events`
//! - `id_sync::federation::slices::b31_peer_classes`
//! - `id_sync::federation::exchange_net`
//!
//! Verifies wire round-trip invariance for `ObservedGate` admissions and
//! hash-chained `RejectionEvent` logs, `to_wire_outcome`/`from_wire_outcome`
//! preservation of `b06::reason_class`, and the `b31::decide` invariant that
//! inbound acceptance is denied whenever the universal gate rejects, even for
//! `PeerClass::FullyTrusted`.
//!
//! Refs #4406, #20785.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::exchange_net::{
    EXCHANGE_ALPN, WireEnvelope, from_wire_outcome, to_wire_outcome,
};
use id_sync::federation::slices::b06_rejection_events::{
    GENESIS, ObservedGate, Visibility, policy_digest, reason_class, verify_chain,
};
use id_sync::federation::slices::b07_conflict_report::{IngestError, IngestOutcome};
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    Envelope, FreshnessWindow, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn signing_key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn signer_auth(seed: u8, identity: &str, scopes: &[&str]) -> SignerAuthorization {
    SignerAuthorization {
        identity: identity.to_owned(),
        verifying_key: signing_key(seed).verifying_key().to_bytes(),
        scopes: scopes.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
    prop_oneof![
        Just(IngressPath::Local),
        Just(IngressPath::Loopback),
        Just(IngressPath::Internal),
        Just(IngressPath::Hosted),
        Just(IngressPath::Remote),
    ]
}

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn gate_evidence_from_reject(reason: &RejectReason) -> GateEvidence {
    match reason {
        RejectReason::Unsigned | RejectReason::InvalidSignature => GateEvidence {
            signature_valid: false,
            ..GateEvidence::all_pass()
        },
        RejectReason::UnknownSigner | RejectReason::SignerMismatch { .. } => GateEvidence {
            signer_authorized: false,
            ..GateEvidence::all_pass()
        },
        RejectReason::SemanticInvalid
        | RejectReason::Stale
        | RejectReason::FutureSkew
        | RejectReason::Replay => GateEvidence {
            semantically_valid: false,
            ..GateEvidence::all_pass()
        },
        RejectReason::NotAuthorized { .. } => GateEvidence {
            scope_authorized: false,
            ..GateEvidence::all_pass()
        },
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Round-tripping an `Envelope` through `WireEnvelope` JSON preserves both
    /// `ObservedGate::admit` results and the resulting `RejectionEvent` digest
    /// and chain head across every `IngressPath`.
    #[test]
    fn wire_envelope_roundtrip_preserves_observed_gate_and_rejection_digest(
        signer_seed in 1u8..=200,
        other_seed in 201u8..=250,
        payload in prop::collection::vec(any::<u8>(), 1..64),
        event_id in any::<[u8; 32]>(),
        issued_at in 100u64..10_000,
        now_offset in 0u64..500,
        path in arb_ingress_path(),
        strip_sig in any::<bool>(),
        wrong_scope in any::<bool>(),
        use_other_key in any::<bool>(),
    ) {
        prop_assert_eq!(EXCHANGE_ALPN, b"/id-fed-exchange/1");
        let freshness = FreshnessWindow {
            max_age: 200,
            max_future_skew: 30,
        };
        let auth = vec![signer_auth(signer_seed, "peer-alpha", &["scope/a"])];
        let mut gate_direct = ObservedGate::new(auth.clone(), freshness);
        let mut gate_wired = ObservedGate::new(auth, freshness);

        let key = if use_other_key {
            signing_key(other_seed)
        } else {
            signing_key(signer_seed)
        };
        let scope = if wrong_scope { "scope/b" } else { "scope/a" };
        let mut env = sign_envelope(&key, "peer-alpha", scope, &payload, event_id, issued_at);
        if strip_sig {
            env.signature = None;
        }

        let wire = WireEnvelope::from(&env);
        let encoded = serde_json::to_string(&wire).expect("WireEnvelope serializes");
        let decoded: WireEnvelope =
            serde_json::from_str(&encoded).expect("WireEnvelope deserializes");
        let env_roundtrip = Envelope::from(decoded);
        prop_assert_eq!(&env, &env_roundtrip);

        let now = issued_at.saturating_add(now_offset);
        let res_direct = gate_direct.admit(path, &env, now);
        let res_wired = gate_wired.admit(path, &env_roundtrip, now);

        prop_assert_eq!(&res_direct, &res_wired);
        prop_assert_eq!(gate_direct.log().len(), gate_wired.log().len());
        prop_assert_eq!(gate_direct.log().head(), gate_wired.log().head());
        prop_assert_eq!(verify_chain(gate_direct.log().events()), Ok(()));
        prop_assert_eq!(verify_chain(gate_wired.log().events()), Ok(()));

        if let Err(reason) = res_direct {
            let outcome: Result<IngestOutcome, IngestError> = Err(IngestError::Rejected(reason.clone()));
            let wire_outcome = to_wire_outcome(&outcome);
            let wire_json = serde_json::to_string(&wire_outcome).expect("WireOutcomeResult json");
            let wire_back = serde_json::from_str(&wire_json).expect("WireOutcomeResult parse");
            let roundtripped = from_wire_outcome(wire_back);
            match roundtripped {
                Err(IngestError::Rejected(r2)) => {
                    prop_assert_eq!(&r2, &reason);
                    prop_assert_eq!(reason_class(&r2), reason_class(&reason));
                }
                other => return Err(TestCaseError::fail(format!("expected Rejected outcome, got {other:?}"))),
            }
        } else {
            prop_assert_eq!(gate_direct.log().head(), GENESIS);
            prop_assert!(gate_direct.log().is_empty());
        }
    }

    /// Coupling `ObservedGate` outcomes to `b31_peer_classes::decide`:
    /// whenever the universal gate refuses an inbound envelope, `decide` MUST
    /// deny `Operation::AcceptData` regardless of `PeerClass` (including
    /// `FullyTrusted`); when the gate admits it, only `FullyTrusted` and
    /// `AcceptSignedFrom` with `AcceptData` configured may allow it.
    #[test]
    fn b31_policy_matrix_never_bypasses_b06_gate_refusal(
        signer_seed in 1u8..=120,
        payload in prop::collection::vec(any::<u8>(), 1..48),
        event_id in any::<[u8; 32]>(),
        issued_at in 1_000u64..5_000,
        peer_class in arb_peer_class(),
        include_accept in any::<bool>(),
        tamper_payload in any::<bool>(),
        path in arb_ingress_path(),
    ) {
        let freshness = FreshnessWindow {
            max_age: 600,
            max_future_skew: 60,
        };
        let auth = vec![signer_auth(signer_seed, "peer-beta", &["sync/main"])];
        let mut gate = ObservedGate::new(auth, freshness);

        let key = signing_key(signer_seed);
        let mut env = sign_envelope(&key, "peer-beta", "sync/main", &payload, event_id, issued_at);
        if tamper_payload {
            env.payload[0] ^= 0xff;
        }

        let mut ops = BTreeSet::new();
        if include_accept {
            ops.insert(Operation::AcceptData);
        }
        ops.insert(Operation::SendData);

        let policy = PeerPolicy {
            peer_id: "peer-beta".to_owned(),
            class: peer_class,
            operations: ops,
            relay_granted: false,
            scope: "sync/main".to_owned(),
            policy_version: 1,
            valid_from: Some(500),
            expires_at: Some(10_000),
        };

        let now = issued_at.saturating_add(10);
        match gate.admit(path, &env, now) {
            Ok(_) => {
                let decision = decide(
                    Some(&policy),
                    Operation::AcceptData,
                    Direction::Inbound,
                    &GateEvidence::all_pass(),
                    now,
                );
                let expected_allow = include_accept
                    && matches!(
                        peer_class,
                        PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
                    );
                prop_assert_eq!(decision == Decision::Allow, expected_allow);
                if peer_class == PeerClass::SendOnly {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                }
                if peer_class == PeerClass::Unknown {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
                }
            }
            Err(reason) => {
                let ev = gate_evidence_from_reject(&reason);
                prop_assert!(!ev.passed());
                let decision = decide(
                    Some(&policy),
                    Operation::AcceptData,
                    Direction::Inbound,
                    &ev,
                    now,
                );
                prop_assert!(
                    matches!(decision, Decision::Deny(_)),
                    "gate refusal {reason:?} must deny AcceptData for {peer_class:?}"
                );
                if include_accept
                    && matches!(
                        peer_class,
                        PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom
                    )
                {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                }
            }
        }
    }

    /// Multi-envelope wire rejections maintain hash-chain integrity, local-only
    /// visibility, signer-order-invariant `policy_digest`, and exact per-class
    /// counts summing to `log.len()`.
    #[test]
    fn multi_wire_rejections_keep_chain_counts_and_policy_digest_invariant(
        seed_a in 1u8..=80,
        seed_b in 81u8..=160,
        steps in prop::collection::vec((arb_ingress_path(), any::<[u8; 32]>(), any::<bool>()), 1..12),
    ) {
        let freshness = FreshnessWindow {
            max_age: 100,
            max_future_skew: 10,
        };
        let a = signer_auth(seed_a, "node-a", &["scope/x"]);
        let b = signer_auth(seed_b, "node-b", &["scope/y"]);
        let d1 = policy_digest(&[a.clone(), b.clone()], freshness);
        let d2 = policy_digest(&[b.clone(), a.clone()], freshness);
        prop_assert_eq!(d1, d2);

        let mut gate = ObservedGate::new(vec![a, b], freshness);
        prop_assert_eq!(gate.policy_digest(), d1);

        let key_a = signing_key(seed_a);
        for (idx, (path, eid, unsigned)) in steps.into_iter().enumerate() {
            let mut env = sign_envelope(
                &key_a,
                "node-a",
                if unsigned { "scope/x" } else { "scope/unauthorized" },
                b"payload",
                eid,
                1000,
            );
            if unsigned {
                env.signature = None;
            }
            let wire_env = Envelope::from(WireEnvelope::from(&env));
            let res = gate.admit(path, &wire_env, 1000 + idx as u64);
            prop_assert!(res.is_err());
        }

        let log = gate.log();
        prop_assert_eq!(verify_chain(log.events()), Ok(()));
        for event in log.events() {
            prop_assert_eq!(event.visibility, Visibility::LocalOnly);
            prop_assert_eq!(event.policy_digest, d1);
        }
        let total_counted: u64 = log.counts().values().copied().sum();
        prop_assert_eq!(total_counted, log.len() as u64);
    }
}
