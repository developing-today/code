//! Property-based tests for `id_sync::federation::slices::b31_peer_classes`
//! (Run 233, Refs #10186).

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
    proptest::collection::btree_set(arb_operation(), 0..=5)
}

fn flip(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: String::from("peer-1"),
        class,
        operations,
        relay_granted,
        scope: String::from("scope-1"),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

#[test]
fn vocabulary_as_str_labels_are_unique_and_non_empty() {
    let classes: BTreeSet<&str> = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(classes.len(), 4);
    assert!(classes.iter().all(|s| !s.is_empty()));

    let ops: BTreeSet<&str> = [
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(ops.len(), 5);
    assert!(ops.iter().all(|s| !s.is_empty()));

    let reasons: BTreeSet<&str> = [
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(reasons.len(), 6);
    assert!(reasons.iter().all(|s| !s.is_empty()));
}

proptest! {
    #[test]
    fn gate_evidence_passed_matches_zero_failed_count(gate in arb_gate()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(GateEvidence::all_pass().passed());
        prop_assert_eq!(GateEvidence::all_pass().failed_count(), 0);
    }

    #[test]
    fn wrong_direction_always_denies_first(
        class in arb_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(Some(&policy), op, flip(op.direction()), &gate, now);
        prop_assert_eq!(verdict, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!verdict.is_allowed());
        prop_assert_eq!(verdict.deny_reason(), Some(DenyReason::WrongDirection));

        let none_verdict = decide(None, op, flip(op.direction()), &gate, now);
        prop_assert_eq!(none_verdict, Decision::Deny(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_or_out_of_window_policy_denies_as_unknown_peer(
        class in arb_active_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in 1u64..=100_000,
    ) {
        let dir = op.direction();

        // Missing policy.
        prop_assert_eq!(
            decide(None, op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Explicit PeerClass::Unknown.
        let explicit_unknown = make_policy(
            PeerClass::Unknown,
            operations.clone(),
            relay_granted,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&explicit_unknown), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // Before valid_from.
        let future_policy = make_policy(
            class,
            operations.clone(),
            relay_granted,
            Some(now + 1),
            None,
        );
        prop_assert!(!future_policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&future_policy), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        // At or after expires_at.
        let expired_policy = make_policy(class, operations, relay_granted, None, Some(now));
        prop_assert!(!expired_policy.in_force_at(now));
        prop_assert_eq!(
            decide(Some(&expired_policy), op, dir, &gate, now),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn completeness_and_cross_tenant_are_never_granted_by_any_class(
        class in arb_active_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, operations, relay_granted, None, None);
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &gate,
                now
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }

    #[test]
    fn accept_data_never_waives_gate_and_enforces_class_and_config(
        class in arb_active_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let configured = operations.contains(&Operation::AcceptData);
        let policy = make_policy(class, operations, relay_granted, None, None);
        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);

        let expected = match class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !configured {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !gate.passed() {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        };
        prop_assert_eq!(verdict, expected);
        prop_assert_eq!(verdict.is_allowed(), matches!(expected, Decision::Allow));
    }

    #[test]
    fn send_data_and_query_relay_enforce_class_config_and_relay_grant(
        class in arb_active_class(),
        operations in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate_a in arb_gate(),
        gate_b in arb_gate(),
        now in any::<u64>(),
    ) {
        let send_configured = operations.contains(&Operation::SendData);
        let policy = make_policy(class, operations, relay_granted, None, None);

        let send_a = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_a, now);
        let send_b = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate_b, now);
        prop_assert_eq!(send_a, send_b);

        let expected_send = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if send_configured {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        };
        prop_assert_eq!(send_a, expected_send);

        let relay = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate_a, now);
        let expected_relay = match class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if relay_granted {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotGrantedByClass)
                }
            }
        };
        prop_assert_eq!(relay, expected_relay);
    }
}
