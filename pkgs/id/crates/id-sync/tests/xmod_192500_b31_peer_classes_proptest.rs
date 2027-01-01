//! Integration property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Covers label distinctness, `GateEvidence` failure counts, `PeerPolicy::in_force_at`
//! validity windows near `u64::MAX`, `Decision` helpers, and the full `decide`
//! precedence and policy matrix (`Refs #10186`).

#![forbid(unsafe_code)]

use std::collections::{BTreeSet, HashSet};

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn peer_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
        Just(PeerClass::Unknown),
    ]
}

fn operation_strategy() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn direction_strategy() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn gate_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn make_policy(
    class: PeerClass,
    accept: bool,
    send: bool,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    let mut operations = BTreeSet::new();
    if accept {
        operations.insert(Operation::AcceptData);
    }
    if send {
        operations.insert(Operation::SendData);
    }
    PeerPolicy {
        peer_id: "peer-x".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "scope-0".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

#[test]
fn enum_labels_are_distinct_lowercase_snake() {
    let classes = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
    ];
    let mut seen_classes = HashSet::new();
    for label in classes {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_classes.insert(label));
    }

    let ops = [
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
    ];
    let mut seen_ops = HashSet::new();
    for label in ops {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_ops.insert(label));
    }

    let reasons = [
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ];
    let mut seen_reasons = HashSet::new();
    for label in reasons {
        assert!(!label.is_empty());
        assert!(label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        assert!(seen_reasons.insert(label));
    }
}

proptest! {
    #[test]
    fn gate_evidence_passed_iff_zero_failures(gate in gate_strategy()) {
        let count = gate.failed_count();
        prop_assert!(count <= 4);
        prop_assert_eq!(gate.passed(), count == 0);
        prop_assert_eq!(
            gate.passed(),
            gate.signature_valid
                && gate.signer_authorized
                && gate.semantically_valid
                && gate.scope_authorized
        );
    }

    #[test]
    fn policy_validity_window_bounds_match_half_open_interval(
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = make_policy(PeerClass::FullyTrusted, true, true, false, valid_from, expires_at);
        let after_start = valid_from.is_none_or(|from| now >= from);
        let before_end = expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), after_start && before_end);
    }

    #[test]
    fn wrong_direction_always_takes_precedence(
        class in peer_class_strategy(),
        op in operation_strategy(),
        dir in direction_strategy(),
        gate in gate_strategy(),
        accept in any::<bool>(),
        send in any::<bool>(),
        relay in any::<bool>(),
        now in any::<u64>(),
    ) {
        prop_assume!(dir != op.direction());
        let policy = make_policy(class, accept, send, relay, None, None);
        let decision = decide(Some(&policy), op, dir, &gate, now);
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
    }

    #[test]
    fn completeness_and_cross_tenant_are_never_granted(
        class in peer_class_strategy(),
        op in prop_oneof![Just(Operation::CompletenessAuthority), Just(Operation::CrossTenantAccess)],
        gate in gate_strategy(),
        accept in any::<bool>(),
        send in any::<bool>(),
        relay in any::<bool>(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, accept, send, relay, None, None);
        let decision = decide(Some(&policy), op, op.direction(), &gate, now);
        prop_assert!(!decision.is_allowed());
        if class == PeerClass::Unknown {
            prop_assert_eq!(decision.deny_reason(), Some(DenyReason::UnknownPeer));
        } else {
            prop_assert_eq!(decision.deny_reason(), Some(DenyReason::NotGrantedByClass));
        }
    }

    #[test]
    fn accept_data_never_bypasses_gate_for_any_class(
        class in peer_class_strategy(),
        gate in gate_strategy(),
        send in any::<bool>(),
        relay in any::<bool>(),
    ) {
        let policy = make_policy(class, true, send, relay, None, None);
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, 100);
        match class {
            PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::SendOnly => prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if gate.passed() {
                    prop_assert_eq!(decision, Decision::Allow);
                    prop_assert!(decision.is_allowed());
                    prop_assert_eq!(decision.deny_reason(), None);
                } else {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                }
            }
        }
    }

    #[test]
    fn query_relay_class_gate_precedes_relay_grant(
        class in peer_class_strategy(),
        relay in any::<bool>(),
        gate in gate_strategy(),
    ) {
        let policy = make_policy(class, true, true, relay, None, None);
        let decision = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, 100);
        match class {
            PeerClass::Unknown => prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer)),
            PeerClass::AcceptSignedFrom => prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids)),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay {
                    prop_assert_eq!(decision, Decision::Allow);
                } else {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
        }
    }
}
