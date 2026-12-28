#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_sync::federation::slices::b31_peer_classes` (Run 76 audit, Refs #4406).

use std::collections::BTreeSet;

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

fn direction_strategy() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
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

fn gate_evidence_strategy() -> impl Strategy<Value = GateEvidence> {
    (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()).prop_map(
        |(signature_valid, signer_authorized, semantically_valid, scope_authorized)| GateEvidence {
            signature_valid,
            signer_authorized,
            semantically_valid,
            scope_authorized,
        },
    )
}

fn peer_policy_strategy() -> impl Strategy<Value = PeerPolicy> {
    (
        "[a-z0-9-]{1,12}",
        peer_class_strategy(),
        prop::collection::btree_set(operation_strategy(), 0..=5),
        any::<bool>(),
        "[a-z0-9/._-]{1,12}",
        any::<u64>(),
        prop::option::of(0u64..1_000),
        prop::option::of(0u64..1_000),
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

fn oracle_decide(
    policy: Option<&PeerPolicy>,
    operation: Operation,
    direction: Direction,
    gate: &GateEvidence,
    now: u64,
) -> Decision {
    if direction != operation.direction() {
        return Decision::Deny(DenyReason::WrongDirection);
    }
    let Some(policy) = policy else {
        return Decision::Deny(DenyReason::UnknownPeer);
    };
    let in_window =
        policy.valid_from.is_none_or(|f| now >= f) && policy.expires_at.is_none_or(|u| now < u);
    if !in_window || policy.class == PeerClass::Unknown {
        return Decision::Deny(DenyReason::UnknownPeer);
    }
    match operation {
        Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
            Decision::Deny(DenyReason::NotGrantedByClass)
        }
        Operation::AcceptData => match policy.class {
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
        },
        Operation::SendData => match policy.class {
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
        },
        Operation::QueryRelay => match policy.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if policy.relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        },
    }
}

proptest! {
    #[test]
    fn decide_matches_directional_policy_matrix_oracle(
        policy in prop::option::of(peer_policy_strategy()),
        operation in operation_strategy(),
        direction in direction_strategy(),
        gate in gate_evidence_strategy(),
        now in 0u64..1_200,
    ) {
        let actual = decide(policy.as_ref(), operation, direction, &gate, now);
        let expected = oracle_decide(policy.as_ref(), operation, direction, &gate, now);
        prop_assert_eq!(actual, expected);

        // Consistency of Decision helper methods.
        prop_assert_eq!(actual.is_allowed(), actual.deny_reason().is_none());
        if let Some(reason) = actual.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
    }

    #[test]
    fn gate_evidence_counts_and_never_bypassed_even_for_fully_trusted(
        gate in gate_evidence_strategy(),
        now in 0u64..1_000,
    ) {
        let manual_fails = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), manual_fails);
        prop_assert_eq!(gate.passed(), manual_fails == 0);
        prop_assert!(gate.failed_count() <= 4);

        let policy = PeerPolicy {
            peer_id: "trusted-peer".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([
                Operation::AcceptData,
                Operation::SendData,
                Operation::QueryRelay,
                Operation::CompletenessAuthority,
                Operation::CrossTenantAccess,
            ]),
            relay_granted: true,
            scope: "scope-main".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let accept_verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        if gate.passed() {
            prop_assert_eq!(accept_verdict, Decision::Allow);
        } else {
            prop_assert_eq!(accept_verdict, Decision::Deny(DenyReason::GateNotPassed));
        }

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        prop_assert_eq!(
            decide(Some(&policy), Operation::CompletenessAuthority, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::CrossTenantAccess, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn validity_window_boundaries_are_half_open_from_inclusive_to_exclusive(
        valid_from in 1u64..500,
        span in 1u64..500,
    ) {
        let expires_at = valid_from + span;
        let policy = PeerPolicy {
            peer_id: "window-peer".to_owned(),
            class: PeerClass::SendOnly,
            operations: BTreeSet::from([Operation::SendData]),
            relay_granted: false,
            scope: "scope".to_owned(),
            policy_version: 2,
            valid_from: Some(valid_from),
            expires_at: Some(expires_at),
        };

        prop_assert!(!policy.in_force_at(valid_from - 1));
        prop_assert!(policy.in_force_at(valid_from));
        prop_assert!(policy.in_force_at(expires_at - 1));
        prop_assert!(!policy.in_force_at(expires_at));

        let gate = GateEvidence::default();
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, valid_from),
            Decision::Allow
        );
        prop_assert_eq!(
            decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }
}
