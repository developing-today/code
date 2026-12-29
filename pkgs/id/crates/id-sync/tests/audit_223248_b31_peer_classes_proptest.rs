#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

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

fn make_policy(
    class: PeerClass,
    operations: BTreeSet<Operation>,
    relay_granted: bool,
    valid_from: Option<u64>,
    expires_at: Option<u64>,
) -> PeerPolicy {
    PeerPolicy {
        peer_id: "peer-1".to_owned(),
        class,
        operations,
        relay_granted,
        scope: "world".to_owned(),
        policy_version: 1,
        valid_from,
        expires_at,
    }
}

fn opposite(dir: Direction) -> Direction {
    match dir {
        Direction::Inbound => Direction::Outbound,
        Direction::Outbound => Direction::Inbound,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn wrong_direction_always_precedes_policy_and_gate(
        has_policy in any::<bool>(),
        class in arb_peer_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let policy = make_policy(class, ops, relay_granted, None, None);
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let d = decide(opt_policy, op, opposite(op.direction()), &gate, now);
        prop_assert_eq!(d, Decision::Deny(DenyReason::WrongDirection));
        prop_assert!(!d.is_allowed());
        prop_assert_eq!(d.deny_reason(), Some(DenyReason::WrongDirection));
    }

    #[test]
    fn unknown_peer_or_out_of_window_policy_always_denies_unknown_peer(
        class in arb_peer_class(),
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        op in arb_operation(),
        gate in arb_gate(),
        from in 100u64..=10_000u64,
        span in 1u64..=10_000u64,
        delta in 1u64..=100u64,
    ) {
        let dir = op.direction();
        prop_assert_eq!(
            decide(None, op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let unknown_pol = make_policy(PeerClass::Unknown, ops.clone(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&unknown_pol), op, dir, &gate, from),
            Decision::Deny(DenyReason::UnknownPeer)
        );

        let bounded = make_policy(class, ops, relay_granted, Some(from), Some(from + span));
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, from - delta),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, from + span),
            Decision::Deny(DenyReason::UnknownPeer)
        );
        prop_assert_eq!(
            decide(Some(&bounded), op, dir, &gate, from + span + delta),
            Decision::Deny(DenyReason::UnknownPeer)
        );
    }

    #[test]
    fn fully_trusted_never_waives_gate_or_operation_config(
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(PeerClass::FullyTrusted, ops.clone(), relay_granted, None, None);

        let accept = decide(Some(&pol), Operation::AcceptData, Direction::Inbound, &gate, now);
        if !ops.contains(&Operation::AcceptData) {
            prop_assert_eq!(accept, Decision::Deny(DenyReason::NotConfigured));
        } else if !gate.passed() {
            prop_assert_eq!(accept, Decision::Deny(DenyReason::GateNotPassed));
        } else {
            prop_assert_eq!(accept, Decision::Allow);
        }

        let send = decide(Some(&pol), Operation::SendData, Direction::Outbound, &gate, now);
        if ops.contains(&Operation::SendData) {
            prop_assert_eq!(send, Decision::Allow);
        } else {
            prop_assert_eq!(send, Decision::Deny(DenyReason::NotConfigured));
        }
    }

    #[test]
    fn send_only_forbids_inbound_and_accept_signed_from_forbids_outbound(
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let send_only = make_policy(PeerClass::SendOnly, ops.clone(), relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&send_only), Operation::AcceptData, Direction::Inbound, &GateEvidence::all_pass(), now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        let send_only_out = decide(Some(&send_only), Operation::SendData, Direction::Outbound, &gate, now);
        if ops.contains(&Operation::SendData) {
            prop_assert_eq!(send_only_out, Decision::Allow);
        } else {
            prop_assert_eq!(send_only_out, Decision::Deny(DenyReason::NotConfigured));
        }

        let accept_only = make_policy(PeerClass::AcceptSignedFrom, ops, relay_granted, None, None);
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::SendData, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
        prop_assert_eq!(
            decide(Some(&accept_only), Operation::QueryRelay, Direction::Outbound, &gate, now),
            Decision::Deny(DenyReason::ClassForbids)
        );
    }

    #[test]
    fn query_relay_completeness_and_cross_tenant_never_granted_by_class_alone(
        class in prop_oneof![
            Just(PeerClass::FullyTrusted),
            Just(PeerClass::SendOnly),
            Just(PeerClass::AcceptSignedFrom),
        ],
        ops in arb_ops_set(),
        relay_granted in any::<bool>(),
        gate in arb_gate(),
        now in any::<u64>(),
    ) {
        let pol = make_policy(class, ops, relay_granted, None, None);

        prop_assert_eq!(
            decide(Some(&pol), Operation::CompletenessAuthority, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );
        prop_assert_eq!(
            decide(Some(&pol), Operation::CrossTenantAccess, Direction::Inbound, &gate, now),
            Decision::Deny(DenyReason::NotGrantedByClass)
        );

        let relay = decide(Some(&pol), Operation::QueryRelay, Direction::Outbound, &gate, now);
        if class == PeerClass::AcceptSignedFrom {
            prop_assert_eq!(relay, Decision::Deny(DenyReason::ClassForbids));
        } else if relay_granted {
            prop_assert_eq!(relay, Decision::Allow);
        } else {
            prop_assert_eq!(relay, Decision::Deny(DenyReason::NotGrantedByClass));
        }
    }

    #[test]
    fn gate_evidence_passed_iff_zero_failures(gate in arb_gate()) {
        prop_assert!(gate.failed_count() <= 4);
        prop_assert_eq!(gate.passed(), gate.failed_count() == 0);
    }

    #[test]
    fn policy_in_force_window_and_stable_labels(
        valid_from in any::<Option<u64>>(),
        expires_at in any::<Option<u64>>(),
        now in any::<u64>(),
        class in arb_peer_class(),
        op in arb_operation(),
    ) {
        let pol = make_policy(class, BTreeSet::new(), false, valid_from, expires_at);
        let expected = valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|u| now < u);
        prop_assert_eq!(pol.in_force_at(now), expected);

        prop_assert!(class.as_str().bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        prop_assert!(op.as_str().bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
    }
}
