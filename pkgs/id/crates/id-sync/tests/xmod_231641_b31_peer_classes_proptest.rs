#![forbid(unsafe_code)]
//! Property-based integration tests for `id_sync::federation::slices::b31_peer_classes`.
//!
//! Exercises the B31 directional peer-class policy matrix: gate evidence
//! invariants, half-open validity windows, wrong-direction precedence,
//! unknown-peer restrictive defaults, inbound gate non-waiver (including
//! `FullyTrusted`), outbound send and `QueryRelay` grant rules, and
//! non-grantable `CompletenessAuthority` / `CrossTenantAccess` invariants.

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

fn arb_active_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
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

fn arb_operations() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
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

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_peer_class(),
        arb_operations(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(any::<u64>()),
        prop::option::of(any::<u64>()),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-x".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-main".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

const fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #[test]
    fn prop_gate_evidence_passed_iff_zero_failures(gate in arb_gate()) {
        let failed = gate.failed_count();
        prop_assert!(failed <= 4);
        prop_assert_eq!(gate.passed(), failed == 0);
        prop_assert_eq!(
            gate.passed(),
            gate.signature_valid
                && gate.signer_authorized
                && gate.semantically_valid
                && gate.scope_authorized
        );
    }

    #[test]
    fn prop_policy_in_force_at_half_open_window_semantics(
        valid_from in prop::option::of(any::<u64>()),
        expires_at in prop::option::of(any::<u64>()),
        now in any::<u64>(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-w".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "scope-1".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };
        let expected = valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|e| now < e);
        prop_assert_eq!(policy.in_force_at(now), expected);

        if let (Some(from), Some(until)) = (valid_from, expires_at)
            && from >= until
        {
            prop_assert!(!policy.in_force_at(now));
        }
    }

    #[test]
    fn prop_wrong_direction_takes_precedence_over_all_policy_states(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let verdict = decide(policy.as_ref(), op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn prop_unknown_absent_or_out_of_window_policy_defaults_to_unknown_peer(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let effective_unknown = match &policy {
            None => true,
            Some(p) => !p.in_force_at(now) || p.class == PeerClass::Unknown,
        };
        prop_assume!(effective_unknown);

        let verdict = decide(policy.as_ref(), op, op.direction(), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::UnknownPeer));
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::UnknownPeer));
    }

    #[test]
    fn prop_accept_data_requires_class_config_and_full_gate_never_waived(
        class in arb_active_class(),
        operations in arb_operations(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 10u64..=1_000_000u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-1".to_owned(),
            policy_version: 2,
            valid_from: Some(0),
            expires_at: Some(now.saturating_add(1)),
        };

        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected = match class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(verdict, expected);
    }

    #[test]
    fn prop_send_data_and_query_relay_directional_matrix(
        class in arb_active_class(),
        operations in arb_operations(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 0u64..=1_000_000u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-o".to_owned(),
            class,
            operations: operations.clone(),
            relay_granted,
            scope: "scope-1".to_owned(),
            policy_version: 3,
            valid_from: None,
            expires_at: None,
        };

        let send_verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_verdict, expected_send);

        let relay_verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_verdict, expected_relay);
    }

    #[test]
    fn prop_completeness_and_cross_tenant_never_granted_by_any_class(
        class in arb_active_class(),
        operations in arb_operations(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 0u64..=1_000_000u64,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-n".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "scope-1".to_owned(),
            policy_version: 4,
            valid_from: None,
            expires_at: None,
        };

        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let verdict = decide(Some(&policy), op, Direction::Inbound, &gate, now);
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }
}
