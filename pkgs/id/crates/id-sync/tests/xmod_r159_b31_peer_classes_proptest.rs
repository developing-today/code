//! Property-based audit suite for `id_sync::federation::slices::b31_peer_classes`
//! (Run 159, Refs #10186).
//!
//! Covers `decide` direction precedence, unknown/out-of-window defaults, universal
//! `GateEvidence` enforcement (never waived for `FullyTrusted`), directional class
//! boundaries (`SendOnly`, `AcceptSignedFrom`, `FullyTrusted`), explicit `relay_granted`
//! gating, permanent denial of `CompletenessAuthority`/`CrossTenantAccess`, and label
//! injectivity.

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

fn opposite_direction(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

fn make_policy(
    class: PeerClass,
    ops: impl IntoIterator<Item = Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-audit".to_owned(),
        class,
        operations: ops.into_iter().collect(),
        relay_granted,
        scope: "world:audit".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

proptest! {
    #[test]
    fn wrong_direction_always_precedes_policy_and_gate_checks(
        class in arb_class(),
        op in arb_operation(),
        gate in arb_gate(),
        relay_granted in any::<bool>(),
        now in any::<u64>(),
    ) {
        let wrong_dir = opposite_direction(op.direction());
        let policy = make_policy(
            class,
            [
                Operation::AcceptData,
                Operation::SendData,
                Operation::QueryRelay,
                Operation::CompletenessAuthority,
                Operation::CrossTenantAccess,
            ],
            relay_granted,
            None,
            None,
        );

        prop_assert_eq!(
            decide(None, op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
        prop_assert_eq!(
            decide(Some(&policy), op, wrong_dir, &gate, now),
            Decision::Deny(DenyReason::WrongDirection)
        );
    }

    #[test]
    fn unknown_and_out_of_window_policies_default_to_unknown_peer(
        op in arb_operation(),
        gate in arb_gate(),
        valid_from in 10_u64..=100_000_u64,
        span in 1_u64..=10_000_u64,
    ) {
        let dir = op.direction();
        let expires_at = valid_from + span;

        prop_assert_eq!(
            decide(None, op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let unknown_policy = make_policy(
            PeerClass::Unknown,
            [Operation::AcceptData, Operation::SendData],
            true,
            None,
            None,
        );
        prop_assert_eq!(
            decide(Some(&unknown_policy), op, dir, &gate, valid_from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let bounded = make_policy(
            PeerClass::FullyTrusted,
            [Operation::AcceptData, Operation::SendData],
            true,
            Some(valid_from),
            Some(expires_at),
        );
        prop_assert!(!bounded.in_force_at(valid_from - 1));
        prop_assert!(bounded.in_force_at(valid_from));
        prop_assert!(bounded.in_force_at(expires_at - 1));
        prop_assert!(!bounded.in_force_at(expires_at));

        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, valid_from - 1),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, expires_at),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn gate_evidence_is_never_waived_for_inbound_acceptance(
        gate in arb_gate(),
        use_accept_signed in any::<bool>(),
        configured in any::<bool>(),
        now in 1_u64..=10_000_u64,
    ) {
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
        prop_assert!(gate.failed_count() <= 4);

        let class = if use_accept_signed {
            PeerClass::AcceptSignedFrom
        } else {
            PeerClass::FullyTrusted
        };
        let ops: Vec<Operation> = if configured {
            vec![Operation::AcceptData]
        } else {
            Vec::new()
        };
        let policy = make_policy(class, ops, false, None, None);

        let verdict = decide(Some(&policy), Operation::AcceptData, Direction::Inbound, &gate, now);
        let expected = if !configured {
            Decision::Deny(DenyReason::NotConfigured)
        } else if !gate.passed() {
            Decision::Deny(DenyReason::GateNotPassed)
        } else {
            Decision::Allow
        };
        prop_assert_eq!(verdict, expected);
        prop_assert_eq!(verdict.is_allowed(), matches!(expected, Decision::Allow));
    }

    #[test]
    fn directional_class_matrix_and_non_class_grants_are_strict(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        has_accept in any::<bool>(),
        has_send in any::<bool>(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in 1_u64..=10_000_u64,
    ) {
        let mut ops = Vec::new();
        if has_accept {
            ops.push(Operation::AcceptData);
        }
        if has_send {
            ops.push(Operation::SendData);
        }
        let policy = make_policy(class, ops, relay_granted, None, None);

        // SendData: AcceptSignedFrom always ClassForbids; others require has_send; gate ignored.
        let send_verdict = decide(Some(&policy), Operation::SendData, Direction::Outbound, &gate, now);
        let expected_send = match class {
            PeerClass::AcceptSignedFrom => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if has_send {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
            PeerClass::Unknown => Decision::Deny(DenyReason::UnknownPeer),
        };
        prop_assert_eq!(send_verdict, expected_send);

        // SendOnly must always forbid AcceptData even with all_pass gate.
        if class == PeerClass::SendOnly {
            prop_assert_eq!(
                decide(
                    Some(&policy),
                    Operation::AcceptData,
                    Direction::Inbound,
                    &GateEvidence::all_pass(),
                    now,
                ),
                Decision::Deny(DenyReason::ClassForbids)
            );
        }

        // QueryRelay: AcceptSignedFrom forbids even if relay_granted is true.
        let relay_verdict = decide(Some(&policy), Operation::QueryRelay, Direction::Outbound, &gate, now);
        let expected_relay = if class == PeerClass::AcceptSignedFrom {
            Decision::Deny(DenyReason::ClassForbids)
        } else if relay_granted {
            Decision::Allow
        } else {
            Decision::Deny(DenyReason::NotGrantedByClass)
        };
        prop_assert_eq!(relay_verdict, expected_relay);

        // CompletenessAuthority and CrossTenantAccess are never granted by any class.
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CompletenessAuthority,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(
                Some(&policy),
                Operation::CrossTenantAccess,
                Direction::Inbound,
                &GateEvidence::all_pass(),
                now,
            ),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
    }
}

#[test]
fn b31_labels_are_unique_and_non_empty() {
    let classes = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
    ];
    let ops = [
        Operation::AcceptData.as_str(),
        Operation::SendData.as_str(),
        Operation::QueryRelay.as_str(),
        Operation::CompletenessAuthority.as_str(),
        Operation::CrossTenantAccess.as_str(),
    ];
    let reasons = [
        DenyReason::UnknownPeer.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
        DenyReason::WrongDirection.as_str(),
    ];

    assert_eq!(classes.into_iter().collect::<BTreeSet<_>>().len(), 4);
    assert_eq!(ops.into_iter().collect::<BTreeSet<_>>().len(), 5);
    assert_eq!(reasons.into_iter().collect::<BTreeSet<_>>().len(), 6);
}
