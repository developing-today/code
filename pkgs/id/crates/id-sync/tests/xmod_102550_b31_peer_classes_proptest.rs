#![forbid(unsafe_code)]

//! Cross-module integration property tests for
//! [`id_sync::federation::slices::b31_peer_classes`].
//!
//! Verifies the full directional peer-class policy matrix: direction-check
//! precedence, half-open validity window boundaries (`[valid_from, expires_at)`),
//! `Unknown` restrictive defaults, `GateEvidence::passed`/`failed_count`,
//! non-bypassable inbound gate enforcement even for `FullyTrusted`, outbound
//! `SendData` and `QueryRelay` class-before-grant rules, and unconditional
//! denial of `CompletenessAuthority` and `CrossTenantAccess` (Refs #10186).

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

fn non_unknown_class_strategy() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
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

fn timestamp_strategy() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn operations_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

fn peer_policy_strategy(
    class_strat: impl Strategy<Value = PeerClass>,
) -> impl Strategy<Value = PeerPolicy> {
    (
        class_strat,
        operations_set_strategy(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(timestamp_strategy()),
        prop::option::of(timestamp_strategy()),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-prop".to_string(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-prop".to_string(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

const fn opposite_direction(direction: Direction) -> Direction {
    match direction {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// Evaluating any operation in the wrong direction always fails with
    /// `WrongDirection`, ahead of policy presence, validity window, or gate.
    #[test]
    fn wrong_direction_always_precedes_policy_and_gate(
        policy in prop::option::of(peer_policy_strategy(peer_class_strategy())),
        operation in operation_strategy(),
        gate in gate_evidence_strategy(),
        now in timestamp_strategy(),
    ) {
        let wrong_dir = opposite_direction(operation.direction());
        let decision = decide(policy.as_ref(), operation, wrong_dir, &gate, now);
        prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(DenyReason::WrongDirection));
    }

    /// `in_force_at` implements the exact half-open interval
    /// `[valid_from, expires_at)`, and missing, out-of-window, or `Unknown`
    /// policies always yield `UnknownPeer`.
    #[test]
    fn validity_window_and_unknown_default_hold(
        policy in prop::option::of(peer_policy_strategy(peer_class_strategy())),
        operation in operation_strategy(),
        gate in gate_evidence_strategy(),
        now in timestamp_strategy(),
    ) {
        let dir = operation.direction();
        if let Some(ref p) = policy {
            let expected_in_force = p.valid_from.is_none_or(|f| now >= f)
                && p.expires_at.is_none_or(|u| now < u);
            prop_assert_eq!(p.in_force_at(now), expected_in_force);

            if !expected_in_force || p.class == PeerClass::Unknown {
                let decision = decide(Some(p), operation, dir, &gate, now);
                prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
            }
        } else {
            let decision = decide(None, operation, dir, &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
        }
    }

    /// `GateEvidence::passed` and `failed_count` stay strictly consistent for
    /// all 16 boolean combinations.
    #[test]
    fn gate_evidence_passed_and_failed_count_invariants(gate in gate_evidence_strategy()) {
        let expected_failed = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), expected_failed);
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), expected_failed == 0);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
    }

    /// `AcceptData` enforces class -> configuration -> full gate in exact
    /// order; `FullyTrusted` never waives any gate requirement.
    #[test]
    fn accept_data_never_bypasses_gate_even_for_fully_trusted(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_evidence_strategy(),
        now in timestamp_strategy(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-accept".to_string(),
            class,
            operations,
            relay_granted,
            scope: "scope-accept".to_string(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let decision = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        let expected = match class {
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

    /// Outbound `SendData` and `QueryRelay` enforce class restrictions ahead
    /// of configuration or relay grants and ignore inbound gate evidence.
    #[test]
    fn send_data_and_query_relay_enforce_class_before_grant(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate_a in gate_evidence_strategy(),
        gate_b in gate_evidence_strategy(),
        now in timestamp_strategy(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-out".to_string(),
            class,
            operations,
            relay_granted,
            scope: "scope-out".to_string(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        let send_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);

        let expected_send = match class {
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

        let relay = decide(
            Some(&policy),
            Operation::QueryRelay,
            Direction::Outbound,
            &gate_a,
            now,
        );
        let expected_relay = match class {
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
        };
        prop_assert_eq!(relay, expected_relay);
    }

    /// `CompletenessAuthority` and `CrossTenantAccess` are never granted by
    /// any peer class, and all enum `as_str` labels are non-empty snake_case.
    #[test]
    fn completeness_and_cross_tenant_are_never_granted(
        class in non_unknown_class_strategy(),
        operations in operations_set_strategy(),
        relay_granted in any::<bool>(),
        gate in gate_evidence_strategy(),
        now in timestamp_strategy(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-never".to_string(),
            class,
            operations,
            relay_granted,
            scope: "scope-never".to_string(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };

        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let decision = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            prop_assert!(!decision.is_allowed());
            prop_assert_eq!(decision.deny_reason(), Some(DenyReason::NotGrantedByClass));
            prop_assert!(!op.as_str().is_empty());
        }

        let class_label = class.as_str();
        prop_assert!(!class_label.is_empty());
        prop_assert!(class_label.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
        prop_assert_eq!(DenyReason::NotGrantedByClass.as_str(), "not_granted_by_class");
    }
}
