//! Property-based tests for B31 directional peer-class policy matrix
//! (`src/federation/slices/b31_peer_classes.rs`, Refs #10186, #4406).
//!
//! Complements the deterministic golden matrix in `tests/federation_b31.rs`
//! with randomized `proptest` coverage over arbitrary `u64` validity windows
//! (including `0`, `u64::MAX`, and inverted windows), arbitrary operation sets,
//! all `PeerClass × Direction × Operation × GateEvidence` combinations, and
//! versioned demotion/revocation snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used)]

#[path = "../src/federation/slices/b31_peer_classes.rs"]
mod b31_peer_classes;

use std::collections::BTreeSet;

use b31_peer_classes::{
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

fn arb_timestamp() -> impl Strategy<Value = u64> {
    prop_oneof![
        Just(0_u64),
        Just(1_u64),
        Just(u64::MAX - 1),
        Just(u64::MAX),
        any::<u64>(),
    ]
}

fn arb_policy() -> impl Strategy<Value = PeerPolicy> {
    (
        arb_peer_class(),
        prop::collection::btree_set(arb_operation(), 0..=5),
        any::<bool>(),
        any::<u64>(),
        prop::option::of(arb_timestamp()),
        prop::option::of(arb_timestamp()),
    )
        .prop_map(
            |(class, operations, relay_granted, policy_version, valid_from, expires_at)| {
                PeerPolicy {
                    peer_id: "peer-prop".to_owned(),
                    class,
                    operations,
                    relay_granted,
                    scope: "scope-prop".to_owned(),
                    policy_version,
                    valid_from,
                    expires_at,
                }
            },
        )
}

fn spec_decide(
    policy: Option<&PeerPolicy>,
    operation: Operation,
    direction: Direction,
    gate: &GateEvidence,
    now: u64,
) -> Decision {
    if direction != operation.direction() {
        return Decision::Deny(DenyReason::WrongDirection);
    }
    let Some(p) = policy else {
        return Decision::Deny(DenyReason::UnknownPeer);
    };
    let in_window = p.valid_from.is_none_or(|f| now >= f) && p.expires_at.is_none_or(|e| now < e);
    if !in_window || p.class == PeerClass::Unknown {
        return Decision::Deny(DenyReason::UnknownPeer);
    }
    match operation {
        Operation::AcceptData => match p.class {
            PeerClass::SendOnly | PeerClass::Unknown => Decision::Deny(DenyReason::ClassForbids),
            PeerClass::FullyTrusted | PeerClass::AcceptSignedFrom => {
                if !p.operations.contains(&Operation::AcceptData) {
                    Decision::Deny(DenyReason::NotConfigured)
                } else if !(gate.signature_valid
                    && gate.signer_authorized
                    && gate.semantically_valid
                    && gate.scope_authorized)
                {
                    Decision::Deny(DenyReason::GateNotPassed)
                } else {
                    Decision::Allow
                }
            }
        },
        Operation::SendData => match p.class {
            PeerClass::AcceptSignedFrom | PeerClass::Unknown => {
                Decision::Deny(DenyReason::ClassForbids)
            }
            PeerClass::FullyTrusted | PeerClass::SendOnly => {
                if p.operations.contains(&Operation::SendData) {
                    Decision::Allow
                } else {
                    Decision::Deny(DenyReason::NotConfigured)
                }
            }
        },
        Operation::QueryRelay => {
            if p.class == PeerClass::AcceptSignedFrom {
                Decision::Deny(DenyReason::ClassForbids)
            } else if p.relay_granted {
                Decision::Allow
            } else {
                Decision::Deny(DenyReason::NotGrantedByClass)
            }
        }
        Operation::CompletenessAuthority | Operation::CrossTenantAccess => {
            Decision::Deny(DenyReason::NotGrantedByClass)
        }
    }
}

proptest! {
    /// `decide` matches the independent specification oracle across all
    /// combinations of policy, direction, operation, gate evidence, and
    /// `u64` timestamps.
    #[test]
    fn decide_matches_spec_oracle(
        policy in prop::option::of(arb_policy()),
        operation in arb_operation(),
        direction in arb_direction(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let actual = decide(policy.as_ref(), operation, direction, &gate, now);
        let expected = spec_decide(policy.as_ref(), operation, direction, &gate, now);
        prop_assert_eq!(actual, expected);
    }

    /// `PeerPolicy::in_force_at` enforces the half-open interval
    /// `[valid_from, expires_at)` including `0`, `u64::MAX`, and inverted
    /// intervals where `valid_from >= expires_at` (never in force).
    #[test]
    fn in_force_at_half_open_boundaries(
        valid_from in prop::option::of(arb_timestamp()),
        expires_at in prop::option::of(arb_timestamp()),
        now in arb_timestamp(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-window".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: false,
            scope: "scope".to_owned(),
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
        if let Some(e) = expires_at {
            prop_assert!(!policy.in_force_at(e));
        }
    }

    /// `FullyTrusted` never bypasses the universal gate: any single failed
    /// gate bit denies `AcceptData` with `GateNotPassed`.
    #[test]
    fn fully_trusted_never_bypasses_gate(
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let policy = PeerPolicy {
            peer_id: "peer-ft".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: true,
            scope: "scope".to_owned(),
            policy_version: 1,
            valid_from: None,
            expires_at: None,
        };
        let verdict = decide(
            Some(&policy),
            Operation::AcceptData,
            Direction::Inbound,
            &gate,
            now,
        );
        if gate.passed() {
            prop_assert_eq!(verdict, Decision::Allow);
        } else {
            prop_assert_eq!(verdict, Decision::Deny(DenyReason::GateNotPassed));
        }
    }

    /// `CompletenessAuthority` and `CrossTenantAccess` are never granted by
    /// any peer class, operation set, relay grant, or gate evidence.
    #[test]
    fn non_class_authorities_are_always_denied(
        policy in prop::option::of(arb_policy()),
        operation in prop_oneof![
            Just(Operation::CompletenessAuthority),
            Just(Operation::CrossTenantAccess),
        ],
        direction in arb_direction(),
        gate in arb_gate(),
        now in arb_timestamp(),
    ) {
        let verdict = decide(policy.as_ref(), operation, direction, &gate, now);
        prop_assert!(matches!(verdict, Decision::Deny(_)));
    }

    /// Demoting a `FullyTrusted` policy snapshot to `SendOnly` or `Unknown`
    /// with a higher `policy_version` immediately revokes inbound acceptance.
    #[test]
    fn versioned_demotion_takes_effect_immediately(
        demoted_class in prop_oneof![Just(PeerClass::SendOnly), Just(PeerClass::Unknown)],
        base_version in 0_u64..(u64::MAX - 1),
        now in arb_timestamp(),
    ) {
        let v1 = PeerPolicy {
            peer_id: "peer-demote".to_owned(),
            class: PeerClass::FullyTrusted,
            operations: BTreeSet::from([Operation::AcceptData, Operation::SendData]),
            relay_granted: false,
            scope: "scope".to_owned(),
            policy_version: base_version,
            valid_from: None,
            expires_at: None,
        };
        let mut v2 = v1.clone();
        v2.class = demoted_class;
        v2.policy_version = base_version + 1;

        let gate = GateEvidence::all_pass();
        prop_assert_eq!(
            decide(Some(&v1), Operation::AcceptData, Direction::Inbound, &gate, now),
            Decision::Allow
        );
        let after = decide(Some(&v2), Operation::AcceptData, Direction::Inbound, &gate, now);
        prop_assert!(matches!(after, Decision::Deny(_)));
    }
}
