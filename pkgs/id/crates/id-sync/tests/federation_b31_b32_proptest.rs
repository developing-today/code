//! Cross-module property-based tests for `b31_peer_classes` × `b32_ingest_gate`.
//!
//! Verifies `b31_peer_classes::decide` across all `(PeerClass, Operation,
//! Direction, GateEvidence)` combinations and policy validity windows, and
//! `b32_ingest_gate::IngestGate::admit` path-agnostic admission/rejection
//! across all `IngressPath::ALL` variants, freshness window boundaries,
//! replay protection, and fail-closed state preservation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use ed25519_dalek::SigningKey;
use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use id_sync::federation::slices::b32_ingest_gate::{
    FreshnessWindow, IngestGate, IngressPath, RejectReason, SignerAuthorization, sign_envelope,
};
use proptest::prelude::*;

fn arb_peer_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn arb_gate_evidence() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

proptest! {
    #[test]
    fn b31_decide_enforces_direction_window_gate_and_non_grantable_ops(
        class in arb_peer_class(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate_evidence(),
        relay_granted in any::<bool>(),
        allow_accept in any::<bool>(),
        allow_send in any::<bool>(),
        valid_from in prop::option::of(0u64..1_000),
        expires_at in prop::option::of(0u64..1_000),
        now in 0u64..1_200,
    ) {
        let mut operations = BTreeSet::new();
        if allow_accept {
            operations.insert(Operation::AcceptData);
        }
        if allow_send {
            operations.insert(Operation::SendData);
        }
        let policy = PeerPolicy {
            peer_id: "peer-prop".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope/main".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };

        let verdict = decide(Some(&policy), op, dir, &gate, now);

        // 1. Wrong direction always fails closed with WrongDirection.
        if dir != op.direction() {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }
        // 2. Out-of-window policy or Unknown class always fails closed with UnknownPeer.
        let in_force = valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(policy.in_force_at(now), in_force);
        if !in_force || class == PeerClass::Unknown {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }
        // 3. CompletenessAuthority and CrossTenantAccess are never granted by any class.
        if matches!(op, Operation::CompletenessAuthority | Operation::CrossTenantAccess) {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
            return Ok(());
        }
        // 4. A relay grant applies only to an outbound-capable class.
        if op == Operation::QueryRelay {
            let expected = if class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            };
            prop_assert_eq!(verdict, expected);
            return Ok(());
        }
        // 5. AcceptData never bypasses failed GateEvidence, even for FullyTrusted.
        if op == Operation::AcceptData && !gate.passed() {
            prop_assert!(matches!(verdict, Decision::Deny(_)));
        }
    }

    #[test]
    fn b32_ingest_gate_is_path_agnostic_and_enforces_freshness_and_replay(
        seed in any::<[u8; 32]>(),
        event_id in any::<[u8; 32]>(),
        payload in prop::collection::vec(any::<u8>(), 1..64),
        issued_at in 1_000u64..10_000,
        max_age in 0u64..1_000,
        max_future_skew in 0u64..1_000,
        path_idx in 0usize..5,
    ) {
        let sk = SigningKey::from_bytes(&seed);
        let vk = sk.verifying_key().to_bytes();
        let mut scopes = BTreeSet::new();
        scopes.insert("scope/allowed".to_owned());

        let auth = SignerAuthorization {
            identity: "signer-1".to_owned(),
            verifying_key: vk,
            scopes,
        };
        let window = FreshnessWindow {
            max_age,
            max_future_skew,
        };
        let path = IngressPath::ALL[path_idx];

        let env = sign_envelope(&sk, "signer-1", "scope/allowed", &payload, event_id, issued_at);

        // Path-agnostic admission: every IngressPath produces the exact same Ok/Err verdict.
        for candidate_path in IngressPath::ALL {
            let mut gate = IngestGate::new(vec![auth.clone()], window);
            let adm = gate.admit(candidate_path, &env, issued_at).unwrap();
            prop_assert_eq!(adm.event_id, event_id);
            prop_assert_eq!(adm.path, candidate_path);
            prop_assert!(gate.is_admitted(&event_id));
            prop_assert_eq!(gate.admitted_count(), 1);
            // Second admission is always Replay.
            prop_assert_eq!(
                gate.admit(candidate_path, &env, issued_at),
                Err(RejectReason::Replay)
            );
        }

        // Stale boundary: now = issued_at + max_age + 1 fails closed with Stale without mutating gate.
        let mut stale_gate = IngestGate::new(vec![auth.clone()], window);
        let stale_now = issued_at.saturating_add(max_age).saturating_add(1);
        prop_assert_eq!(
            stale_gate.admit(path, &env, stale_now),
            Err(RejectReason::Stale)
        );
        prop_assert_eq!(stale_gate.admitted_count(), 0);

        // Future skew boundary: now < issued_at - max_future_skew fails closed with FutureSkew.
        if let Some(skew_now) = issued_at.checked_sub(max_future_skew.saturating_add(1)) {
            let mut skew_gate = IngestGate::new(vec![auth.clone()], window);
            prop_assert_eq!(
                skew_gate.admit(path, &env, skew_now),
                Err(RejectReason::FutureSkew)
            );
            prop_assert_eq!(skew_gate.admitted_count(), 0);
        }

        // Unauthorized scope fails closed with NotAuthorized.
        let mut scope_gate = IngestGate::new(vec![auth], window);
        let bad_scope_env =
            sign_envelope(&sk, "signer-1", "scope/denied", &payload, event_id, issued_at);
        prop_assert_eq!(
            scope_gate.admit(path, &bad_scope_env, issued_at),
            Err(RejectReason::NotAuthorized {
                scope: "scope/denied".to_owned(),
            })
        );
        prop_assert_eq!(scope_gate.admitted_count(), 0);
    }
}
