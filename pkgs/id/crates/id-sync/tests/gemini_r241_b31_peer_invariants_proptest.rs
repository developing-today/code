//! Complementary invariant property-based tests for
//! `id_sync::federation::slices::b31_peer_classes` (Run 241, Refs #10186).
//!
//! Focuses on unbounded validity windows (`None` bounds), `Decision` helper
//! consistency (`is_allowed()` vs. `deny_reason()`), `GateEvidence::all_pass`
//! invariants, and default-deny behavior when no policy is supplied.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_sync::federation::slices::b31_peer_classes::{
    Decision, DenyReason, Direction, GateEvidence, Operation, PeerClass, PeerPolicy, decide,
};
use proptest::prelude::*;

fn arb_operation() -> impl Strategy<Value = Operation> {
    prop_oneof![
        Just(Operation::AcceptData),
        Just(Operation::SendData),
        Just(Operation::QueryRelay),
        Just(Operation::CompletenessAuthority),
        Just(Operation::CrossTenantAccess),
    ]
}

fn arb_direction() -> impl Strategy<Value = Direction> {
    prop_oneof![Just(Direction::Inbound), Just(Direction::Outbound)]
}

fn arb_class() -> impl Strategy<Value = PeerClass> {
    prop_oneof![
        Just(PeerClass::FullyTrusted),
        Just(PeerClass::SendOnly),
        Just(PeerClass::AcceptSignedFrom),
    ]
}

#[test]
fn gate_evidence_all_pass_has_zero_failures() {
    let gate = GateEvidence::all_pass();
    assert!(gate.passed());
    assert_eq!(gate.failed_count(), 0);
}

proptest! {
    /// Absent peer policy is always default-denied, regardless of
    /// operation, direction, or timestamp. Production checks direction
    /// before policy absence, so a direction the operation does not
    /// have denies as `WrongDirection`; in the operation's own
    /// direction the absent policy denies as `UnknownPeer`.
    #[test]
    fn absent_policy_is_always_denied(
        op in arb_operation(),
        dir in arb_direction(),
        now in any::<u64>(),
    ) {
        let gate = GateEvidence::all_pass();
        let decision = decide(None, op, dir, &gate, now);
        let expected_reason = if dir != op.direction() {
            DenyReason::WrongDirection
        } else {
            DenyReason::UnknownPeer
        };
        prop_assert_eq!(decision, Decision::Deny(expected_reason));
        prop_assert!(!decision.is_allowed());
        prop_assert_eq!(decision.deny_reason(), Some(expected_reason));
    }

    /// A policy with both `valid_from: None` and `expires_at: None` is in force
    /// at every `u64` timestamp including `0` and `u64::MAX`.
    #[test]
    fn unbounded_policy_in_force_at_all_timestamps(
        class in arb_class(),
        now in prop_oneof![Just(0u64), Just(u64::MAX), any::<u64>()],
    ) {
        let policy = PeerPolicy {
            peer_id: String::from("peer-unbounded"),
            class,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: String::from("scope-default"),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        prop_assert!(policy.in_force_at(now));
    }

    /// `Decision::is_allowed()` is strictly the negation of `deny_reason().is_some()`.
    #[test]
    fn decision_helpers_are_mutually_exclusive(
        class in arb_class(),
        op in arb_operation(),
        dir in arb_direction(),
        now in any::<u64>(),
        relay_granted in any::<bool>(),
    ) {
        let mut ops = BTreeSet::new();
        ops.insert(op);
        let policy = PeerPolicy {
            peer_id: String::from("peer-decision"),
            class,
            operations: ops,
            relay_granted,
            scope: String::from("scope-check"),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let gate = GateEvidence::all_pass();
        let decision = decide(Some(&policy), op, dir, &gate, now);
        prop_assert_eq!(decision.is_allowed(), decision.deny_reason().is_none());
        if let Some(reason) = decision.deny_reason() {
            prop_assert!(!reason.as_str().is_empty());
        }
    }
}
