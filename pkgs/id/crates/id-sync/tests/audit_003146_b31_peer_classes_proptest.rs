//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Run 212 (`id-sync-audit-003146-b31-peer-classes-v1`)
//! Refs #10186

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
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

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9_-]{1,16}",
        arb_peer_class(),
        arb_operations_set(),
        any::<bool>(),
        "[a-z0-9_/:.-]{1,16}",
        any::<u64>(),
        prop::option::of(any::<u64>()),
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            |(
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            )| PeerPolicy {
                peer_id,
                class,
                operations,
                relay_granted,
                scope,
                policy_version,
                valid_from,
                expires_at,
            },
        )
}

proptest! {
    #[test]
    fn gate_evidence_failed_count_matches_passed_and_flags(gate in arb_gate()) {
        let expected_failures = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), expected_failures);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), expected_failures == 0);
        if gate.passed() {
            prop_assert_eq!(gate, GateEvidence::all_pass());
        }
    }

    #[test]
    fn policy_validity_window_half_open_semantics(
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "scope/main".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };
        let lower_ok = valid_from.is_none_or(|from| now >= from);
        let upper_ok = expires_at.is_none_or(|until| now < until);
        prop_assert_eq!(policy.in_force_at(now), lower_ok && upper_ok);

        if let (Some(from), Some(until)) = (valid_from, expires_at)
            && from >= until
        {
            prop_assert!(!policy.in_force_at(now));
        }
    }

    #[test]
    fn wrong_direction_always_takes_precedence(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        let decision = decide(policy.as_ref(), op, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_missing_or_out_of_window_policy_defaults_to_unknown_peer(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let is_unknown = match policy.as_ref() {
            None => true,
            Some(p) => !p.in_force_at(now) || p.class == PeerClass::Unknown,
        };
        if is_unknown {
            let decision = decide(policy.as_ref(), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    #[test]
    fn completeness_and_cross_tenant_are_never_granted_by_any_active_class(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
        is_cross_tenant in any::<bool>(),
    ) {
        prop_assume!(policy.class != PeerClass::Unknown);
        policy.valid_from = None;
        policy.expires_at = None;
        policy.relay_granted = true;
        policy.operations.insert(Operation::CompletenessAuthority);
        policy.operations.insert(Operation::CrossTenantAccess);

        let op = if is_cross_tenant {
            Operation::CrossTenantAccess
        } else {
            Operation::CompletenessAuthority
        };
        let decision = decide(Some(&policy), op, op.direction(), &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
    }

    #[test]
    fn accept_data_enforces_class_configuration_and_universal_gate(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        prop_assume!(policy.class != PeerClass::Unknown);
        policy.valid_from = None;
        policy.expires_at = None;

        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        let expected = match policy.class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !policy.operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(decision, expected);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
    }

    #[test]
    fn send_data_and_query_relay_are_gate_independent_and_respect_class(
        mut policy in arb_policy(),
        gate_a in arb_gate(),
        gate_b in arb_gate(),
        now in any::<u64>(),
    ) {
        prop_assume!(policy.class != PeerClass::Unknown);
        policy.valid_from = None;
        policy.expires_at = None;

        let send_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);

        let expected_send = match policy.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_a, expected_send);

        let relay_a = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let relay_b = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate_b,
            now,
        );
        prop_assert_eq!(relay_a, relay_b);

        let expected_relay = if policy.class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if policy.relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_a, expected_relay);
    }

    #[test]
    fn decision_helpers_and_string_labels_are_consistent(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        dir in arb_direction(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let decision = decide(policy.as_ref(), op, dir, &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
        prop_assert!(!op.as_str().is_empty());
        if let Some(reason) = decision.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
        if let Some(p) = policy {
            prop_assert!(!p.class.as_str().is_empty());
        }
    }
}
