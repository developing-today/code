//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes` (Run 175).
//!
//! Complements existing policy-matrix tests by focusing on:
//! - inverted and degenerate validity windows (`valid_from >= expires_at` always fail-closed),
//! - policy version / metadata invariance (peer_id, scope, policy_version never alter verdicts),
//! - monotonicity under class demotion (demoting `FullyTrusted` -> `SendOnly`/`AcceptSignedFrom`
//!   -> `Unknown` never grants a previously denied operation),
//! - `QueryRelay` grant independence from `policy.operations` and strict precedence of
//!   `ClassForbids` over `relay_granted`,
//! - exhaustive label uniqueness across `PeerClass::as_str`, `Operation::as_str`, and
//!   `DenyReason::as_str`.
//!
//! Refs #10186.

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn arb_gate() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn arb_operations_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn inverted_or_zero_width_validity_window_always_fails_closed(
        class in arb_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        a in any::<u64>(),
        b in any::<u64>(),
        now in any::<u64>(),
    ) {
        let (until, from) = if a <= b { (a, b) } else { (b, a) };
        let policy = PeerPolicy {
            peer_id: "peer-window".to_owned(),
            class,
            operations: ops,
            relay_granted,
            scope: "scope-main".to_owned(),
            policy_version: 1,
            valid_from: Some(from),
            expires_at: Some(until),
        };
        prop_assert!(!policy.in_force_at(now));
        let decision = decide(Some(&policy), op, op.direction(), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::UnknownPeer));
    }

    #[test]
    fn metadata_fields_never_alter_policy_decision(
        class in arb_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
        peer_a in "[a-z0-9_-]{0,16}",
        peer_b in "[a-z0-9_-]{0,16}",
        scope_a in "[a-z0-9_-]{0,16}",
        scope_b in "[a-z0-9_-]{0,16}",
        ver_a in any::<u64>(),
        ver_b in any::<u64>(),
    ) {
        let policy_a = PeerPolicy {
            peer_id: peer_a,
            class,
            operations: ops.clone(),
            relay_granted,
            scope: scope_a,
            policy_version: ver_a,
            valid_from: None,
            expires_at: None,
        };
        let policy_b = PeerPolicy {
            peer_id: peer_b,
            class,
            operations: ops,
            relay_granted,
            scope: scope_b,
            policy_version: ver_b,
            valid_from: None,
            expires_at: None,
        };
        prop_assert_eq!(
            decide(Some(&policy_a), op, dir, &gate, now),
            decide(Some(&policy_b), op, dir, &gate, now)
        );
    }

    #[test]
    fn demoting_fully_trusted_never_expands_allowed_operations(
        demoted in prop_oneof![
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
            Just(PeerClass::Unknown),
        ],
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let full = PeerPolicy {
            peer_id: "peer-demote".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: ops.clone(),
            relay_granted,
            scope: "scope".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let lower = PeerPolicy {
            class: demoted,
            policy_version: 2,
            ..full.clone()
        };
        let d_full = decide(Some(&full), op, dir, &gate, now);
        let d_lower = decide(Some(&lower), op, dir, &gate, now);
        if d_lower.is_allowed() {
            prop_assert!(
                d_full.is_allowed(),
                "demotion to {demoted:?} allowed {op:?}/{dir:?} that FullyTrusted denied"
            );
        }
    }

    #[test]
    fn query_relay_depends_on_class_and_grant_not_operations_set(
        class in arb_class(),
        ops in arb_operations_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-relay".to_owned(),
            class,
            operations: ops,
            relay_granted,
            scope: "scope".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };
        let decision = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate,
            now,
        );
        let expected = match class {
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(decision, expected);
    }

    #[test]
    fn gate_evidence_failed_count_bounds_and_all_pass_identity(
        gate in arb_gate(),
    ) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert_eq!(gate.passed(), gate == GateEvidence::all_pass());
    }
}

#[test]
fn vocabulary_labels_are_unique_non_empty_snake_case() -> Result<(), String> {
    let classes: BTreeSet<&str> = [
        PeerClass::FullyTrusted,
        PeerClass::SendOnly,
        PeerClass::AcceptSignedFrom,
        PeerClass::Unknown,
    ]
    .into_iter()
    .map(PeerClass::as_str)
    .collect();
    if classes.len() != 4 {
        return Err("PeerClass::as_str labels must be distinct".to_owned());
    }

    let ops: BTreeSet<&str> = [
        Operation::AcceptData,
        Operation::SendData,
        Operation::QueryRelay,
        Operation::CompletenessAuthority,
        Operation::CrossTenantAccess,
    ]
    .into_iter()
    .map(Operation::as_str)
    .collect();
    if ops.len() != 5 {
        return Err("Operation::as_str labels must be distinct".to_owned());
    }

    let reasons: BTreeSet<&str> = [
        DenyReason::UnknownPeer,
        DenyReason::NotConfigured,
        DenyReason::ClassForbids,
        DenyReason::GateNotPassed,
        DenyReason::NotGrantedByClass,
        DenyReason::WrongDirection,
    ]
    .into_iter()
    .map(DenyReason::as_str)
    .collect();
    if reasons.len() != 6 {
        return Err("DenyReason::as_str labels must be distinct".to_owned());
    }

    for label in classes.into_iter().chain(ops).chain(reasons) {
        if label.is_empty()
            || !label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return Err(format!("non-snake_case label: {label}"));
        }
    }
    Ok(())
}
