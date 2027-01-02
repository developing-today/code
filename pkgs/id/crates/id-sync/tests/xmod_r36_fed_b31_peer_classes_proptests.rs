//! Run 36 property-based tests for `federation::slices::b31_peer_classes` (Refs #4406).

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

fn arb_ops_set() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(arb_operation(), 0..=5)
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_class(),
        arb_ops_set(),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(0u64..10_000),
        prop::option::of(0u64..10_000),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-prop".to_string(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-main".to_string(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

proptest! {
    /// Wrong direction always yields `Deny(WrongDirection)` regardless of
    /// policy presence, class, validity window, or gate evidence.
    #[test]
    fn prop_b31_wrong_direction_has_strict_top_precedence(
        policy in prop::option::of(arb_policy()),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..20_000,
    ) {
        let wrong_dir = match op.direction() {
            Direction::Inbound => Direction::Outbound,
            Direction::Outbound => Direction::Inbound,
        };
        prop_assert_eq!(
            decide(policy.as_ref(), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    /// Unknown peer (None, PeerClass::Unknown, or outside [valid_from, expires_at))
    /// always yields `Deny(UnknownPeer)` for every operation in its valid direction.
    #[test]
    fn prop_b31_unknown_or_out_of_window_always_denied_as_unknown_peer(
        mut policy in arb_policy(),
        op in arb_operation(),
        gate in arb_gate(),
        now in 0u64..20_000,
    ) {
        let dir = op.direction();
        // None policy -> UnknownPeer
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Policy outside validity window -> UnknownPeer
        if !policy.in_force_at(now) {
            prop_assert_eq!(
                decide(Some(&policy), op, dir, &gate, now),
                Decision::Deny(DenyReason::UnknownPeer)
            );
        }

        // Explicit PeerClass::Unknown -> UnknownPeer even when in force
        policy.class = PeerClass::Unknown;
        policy.valid_from = None;
        policy.expires_at = None;
        prop_assert!(policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    /// CompletenessAuthority and CrossTenantAccess are never granted by any
    /// peer class, operation set, relay_granted flag, or passing gate.
    #[test]
    fn prop_b31_completeness_and_cross_tenant_never_allowed(
        policy in arb_policy(),
        gate in arb_gate(),
        now in 0u64..20_000,
    ) {
        for op in [Operation::CompletenessAuthority, Operation::CrossTenantAccess] {
            let decision = decide(Some(&policy), op, op.direction(), &gate, now);
            prop_assert_ne!(decision, Decision::Allow);
            if policy.in_force_at(now) && policy.class != PeerClass::Unknown {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }

    /// GateEvidence::passed() is strictly conjunctive across all 4 flags, and
    /// AcceptData is NEVER allowed when any single gate check fails — even for
    /// PeerClass::FullyTrusted.
    #[test]
    fn prop_b31_accept_data_never_waives_gate_for_any_class(
        class in prop_oneof![Just(PeerClass::FullyTrusted), Just(PeerClass::AcceptSignedFrom)],
        gate in arb_gate(),
        now in 0u64..20_000,
    ) {
        let expected_passed = gate.signature_valid
            && gate.signer_authorized
            && gate.semantically_valid
            && gate.scope_authorized;
        prop_assert_eq!(gate.passed(), expected_passed);

        let mut ops = BTreeSet::new();
        ops.insert(Operation::AcceptData);
        let policy = PeerPolicy {
            peer_id: "peer-1".to_string(),
            class,
            operations: ops,
            relay_granted: true,
            scope: "s".to_string(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let decision = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        if expected_passed {
            prop_assert_eq!(decision, Decision::Allow);
        } else {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    /// Directional class separation: SendOnly forbids AcceptData regardless of
    /// operations/gate; AcceptSignedFrom forbids SendData regardless of operations;
    /// QueryRelay needs both outbound permission and a separate relay grant.
    #[test]
    fn prop_b31_directional_matrix_and_relay_grant_isolation(
        mut policy in arb_policy(),
        gate in arb_gate(),
        now in 0u64..20_000,
    ) {
        policy.valid_from = None;
        policy.expires_at = None;

        // SendOnly -> Inbound AcceptData always ClassForbids
        let mut send_only = policy.clone();
        send_only.class = PeerClass::SendOnly;
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        // Outbound SendData depends strictly on operations containing SendData (ignores gate)
        let send_dec = decide(Some(&send_only), Operation::SendData, Direction::Outbound, &gate, now);
        if send_only.operations.contains(&Operation::SendData) {
            prop_assert_eq!(send_dec, Decision::Allow);
        } else {
            prop_assert_eq!(send_dec, Decision::Deny(DenyReason::NotConfigured));
        }

        // AcceptSignedFrom -> Outbound SendData always ClassForbids
        let mut accept_only = policy.clone();
        accept_only.class = PeerClass::AcceptSignedFrom;
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );

        // A grant cannot lift a class prohibition on outbound requests.
        if policy.class != PeerClass::Unknown {
            let relay_dec = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
            if policy.class == PeerClass::AcceptSignedFrom {
                prop_assert_eq!(relay_dec, Decision::Deny(DenyReason::ClassForbids));
            } else if policy.relay_granted {
                prop_assert_eq!(relay_dec, Decision::Allow);
            } else {
                prop_assert_eq!(relay_dec, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }

    /// Inverted validity windows (`valid_from >= expires_at`) are never in force
    /// for any timestamp `now`.
    #[test]
    fn prop_b31_inverted_or_empty_window_never_in_force(
        from in 0u64..10_000,
        delta in 0u64..10_000,
        now in 0u64..20_000,
        dir in arb_direction(),
    ) {
        let expires = from;
        let valid_from = from + delta;
        let policy = PeerPolicy {
            peer_id: "p".to_string(),
            class: PeerClass::FullyTrusted,
            operations: [Operation::AcceptData, Operation::SendData].into_iter().collect(),
            relay_granted: true,
            scope: "s".to_string(),
            policy_version: 1,
            valid_from: Some(valid_from),
            expires_at: Some(expires),
        };
        prop_assert!(!policy.in_force_at(now));
        let op = match dir {
            Direction::Inbound => Operation::AcceptData,
            Direction::Outbound => Operation::SendData,
        };
        prop_assert_eq!(
            decide(Some(&policy), op, dir, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }
}
