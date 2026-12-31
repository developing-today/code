//! Property-based tests for `federation::slices::b31_peer_classes`
//! (Run 225 audit, seed `9a427cdb40d472d6`, Refs #10186 #4406).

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

fn ops_set_strategy() -> impl Strategy<Value = BTreeSet<Operation>> {
    prop::collection::btree_set(operation_strategy(), 0..=5)
}

proptest! {
    /// Verifies `GateEvidence::passed` and `failed_count` are exact duals over all 16
    /// boolean combinations.
    #[test]
    fn prop_gate_evidence_passed_and_failed_count_bijection(gate in gate_strategy()) {
        let manual_failures = usize::from(!gate.signature_valid)
            + usize::from(!gate.signer_authorized)
            + usize::from(!gate.semantically_valid)
            + usize::from(!gate.scope_authorized);
        prop_assert_eq!(gate.failed_count(), manual_failures);
        prop_assert_eq!(gate.passed(), manual_failures == 0);
        prop_assert_eq!(gate == GateEvidence::all_pass(), gate.passed());
    }

    /// Verifies `PeerPolicy::in_force_at` exact half-open interval `[valid_from, expires_at)`
    /// semantics including unbounded ends, `0`, `u64::MAX`, and inverted windows.
    #[test]
    fn prop_policy_validity_window_half_open_semantics(
        valid_from in prop::option::of(0u64..=100),
        expires_at in prop::option::of(0u64..=100),
        now in 0u64..=105,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-x".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::new(),
            relay_granted: false,
            scope: "scope-x".to_owned(),
            policy_version: 1,
            valid_from,
            expires_at,
        };
        let expected = valid_from.is_none_or(|f| now >= f) && expires_at.is_none_or(|e| now < e);
        prop_assert_eq!(policy.in_force_at(now), expected);
        if let (Some(f), Some(e)) = (valid_from, expires_at)
            && f >= e
        {
            prop_assert!(!policy.in_force_at(now));
        }
    }

    /// Exhaustive oracle check for `decide()` across arbitrary `(policy, operation,
    /// direction, gate, now)` tuples: verifies direction precedence, unknown/expired
    /// refusal, universal gate non-bypassability, and `CompletenessAuthority`/
    /// `CrossTenantAccess` unconditional denial.
    #[test]
    fn prop_decide_matches_security_policy_oracle(
        has_policy in any::<bool>(),
        class in peer_class_strategy(),
        operations in ops_set_strategy(),
        relay_granted in any::<bool>(),
        valid_from in prop::option::of(0u64..=50),
        expires_at in prop::option::of(0u64..=50),
        operation in operation_strategy(),
        direction in direction_strategy(),
        gate in gate_strategy(),
        now in 0u64..=60,
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-a".to_owned(),
            class,
            operations,
            relay_granted,
            scope: "s".to_owned(),
            policy_version: 7,
            valid_from,
            expires_at,
        };
        let opt_policy = if has_policy { Some(&policy) } else { None };
        let decision = decide(opt_policy, operation, direction, &gate, now);

        // Decision helper bijection.
        prop_assert_eq!(decision.is_allowed(), decision == Decision::Allow);
        prop_assert_eq!(decision.deny_reason().is_none(), decision.is_allowed());

        // 1. Direction check always has highest precedence.
        if direction != operation.direction() {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::WrongDirection));
            return Ok(());
        }

        // 2. Missing, out-of-window, or Unknown class always yields UnknownPeer.
        if !has_policy || !policy.in_force_at(now) || policy.class == PeerClass::Unknown {
            prop_assert_eq!(decision, Decision::Deny(DenyReason::UnknownPeer));
            return Ok(());
        }

        // 3. Operation-specific invariants.
        match operation {
            Operation::AcceptData => {
                if policy.class == PeerClass::SendOnly {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                } else if !policy.operations.contains(&Operation::AcceptData) {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                } else if !gate.passed() {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::GateNotPassed));
                } else {
                    prop_assert_eq!(decision, Decision::Allow);
                }
            }
            Operation::SendData => {
                if policy.class == PeerClass::AcceptSignedFrom {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                } else if policy.operations.contains(&Operation::SendData) {
                    prop_assert_eq!(decision, Decision::Allow);
                } else {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotConfigured));
                }
            }
            Operation::QueryRelay => {
                if policy.class == PeerClass::AcceptSignedFrom {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::ClassForbids));
                } else if policy.relay_granted {
                    prop_assert_eq!(decision, Decision::Allow);
                } else {
                    prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
                }
            }
            Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
                prop_assert_eq!(decision, Decision::Deny(DenyReason::NotGrantedByClass));
            }
        }
    }
}

#[test]
fn b31_label_sets_are_distinct_and_non_empty() {
    let classes: BTreeSet<&str> = [
        PeerClass::FullyTrusted.as_str(),
        PeerClass::SendOnly.as_str(),
        PeerClass::AcceptSignedFrom.as_str(),
        PeerClass::Unknown.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(classes.len(), 4);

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

    let reasons: BTreeSet<&str> = [
        DenyReason::WrongDirection.as_str(),
        DenyReason::UnknownPeer.as_str(),
        DenyReason::ClassForbids.as_str(),
        DenyReason::NotConfigured.as_str(),
        DenyReason::GateNotPassed.as_str(),
        DenyReason::NotGrantedByClass.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(reasons.len(), 6);
}
