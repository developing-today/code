//! Property-based tests for `lock_diff` invariants (#21488).
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2027-01-02T02:34:43Z / 2027-01-01T20:34:43-06:00
//! - Seed: Gemini|2027-01-02T02:34:43Z|2027-01-01T20:34:43-06:00
//! - Refs #21488, Refs #4403, Refs #25105

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks};
use proptest::prelude::*;

const ROLES: [&str; 4] = ["member", "builder", "moderator", "guest"];

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_role_name() -> impl Strategy<Value = String> {
    prop::sample::select(ROLES.to_vec()).prop_map(str::to_owned)
}

fn arb_leaf_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_role_name().prop_map(LockExpr::Role),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        arb_leaf_expr(),
        prop::collection::vec(arb_leaf_expr(), 1..4).prop_map(LockExpr::AllOf),
        prop::collection::vec(arb_leaf_expr(), 1..4).prop_map(LockExpr::AnyOf),
    ]
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=5)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (0u8..16u8).prop_map(|bits| {
        let mut roles = BTreeSet::new();
        for (idx, role) in ROLES.iter().enumerate() {
            if (bits & (1u8 << idx)) != 0 {
                roles.insert((*role).to_owned());
            }
        }
        AdmissionFacts {
            roles,
            ..AdmissionFacts::default()
        }
    })
}

fn invert_change(change: &LockChange) -> LockChange {
    match change {
        LockChange::Added { verb, nodes, depth } => LockChange::Removed {
            verb: *verb,
            nodes: *nodes,
            depth: *depth,
        },
        LockChange::Removed { verb, nodes, depth } => LockChange::Added {
            verb: *verb,
            nodes: *nodes,
            depth: *depth,
        },
        LockChange::Changed {
            verb,
            before_nodes,
            after_nodes,
            before_depth,
            after_depth,
        } => LockChange::Changed {
            verb: *verb,
            before_nodes: *after_nodes,
            after_nodes: *before_nodes,
            before_depth: *after_depth,
            after_depth: *before_depth,
        },
    }
}

fn invert_effect(effect: LockEffect) -> LockEffect {
    match effect {
        LockEffect::Widens => LockEffect::Narrows,
        LockEffect::Narrows => LockEffect::Widens,
        LockEffect::Mixed => LockEffect::Mixed,
        LockEffect::Neutral => LockEffect::Neutral,
    }
}

proptest! {
    #[test]
    fn diff_locks_is_reflexive_strictly_ordered_and_dual(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let forward = diff_locks(&before, &after);
        let reverse = diff_locks(&after, &before);

        // Strictly ascending verb order with no duplicates.
        for pair in forward.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        // Swapping before/after inverts Added <-> Removed and before/after counts.
        let expected_reverse: Vec<LockChange> = forward.iter().map(invert_change).collect();
        prop_assert_eq!(&reverse, &expected_reverse);

        // Helper accessor consistency on every emitted LockChange.
        for change in &forward {
            match change {
                LockChange::Added { nodes, depth, .. } => {
                    prop_assert!(change.is_added());
                    prop_assert!(!change.is_removed() && !change.is_changed());
                    prop_assert_eq!(change.kind_name(), "added");
                    prop_assert_eq!(change.before_nodes(), None);
                    prop_assert_eq!(change.after_nodes(), Some(*nodes));
                    prop_assert_eq!(change.before_depth(), None);
                    prop_assert_eq!(change.after_depth(), Some(*depth));
                }
                LockChange::Removed { nodes, depth, .. } => {
                    prop_assert!(change.is_removed());
                    prop_assert!(!change.is_added() && !change.is_changed());
                    prop_assert_eq!(change.kind_name(), "removed");
                    prop_assert_eq!(change.before_nodes(), Some(*nodes));
                    prop_assert_eq!(change.after_nodes(), None);
                    prop_assert_eq!(change.before_depth(), Some(*depth));
                    prop_assert_eq!(change.after_depth(), None);
                }
                LockChange::Changed {
                    before_nodes,
                    after_nodes,
                    before_depth,
                    after_depth,
                    ..
                } => {
                    prop_assert!(change.is_changed());
                    prop_assert!(!change.is_added() && !change.is_removed());
                    prop_assert_eq!(change.kind_name(), "changed");
                    prop_assert_eq!(change.before_nodes(), Some(*before_nodes));
                    prop_assert_eq!(change.after_nodes(), Some(*after_nodes));
                    prop_assert_eq!(change.before_depth(), Some(*before_depth));
                    prop_assert_eq!(change.after_depth(), Some(*after_depth));
                }
            }
        }
    }

    #[test]
    fn assess_effect_reflexivity_duality_and_empty_probes(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..16),
    ) {
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&before, &after, verb, &[]), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        prop_assert_eq!(rev, invert_effect(fwd));

        // Accessor invariants on LockEffect.
        prop_assert_eq!(fwd.is_widening(), matches!(fwd, LockEffect::Widens | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_narrowing(), matches!(fwd, LockEffect::Narrows | LockEffect::Mixed));
        prop_assert_eq!(fwd.is_neutral(), matches!(fwd, LockEffect::Neutral));
        prop_assert!(!fwd.as_str().is_empty());
    }

    #[test]
    fn adding_lock_never_widens_and_removing_lock_never_narrows(
        verb in arb_verb(),
        expr in arb_lock_expr(),
        probes in prop::collection::vec(arb_facts(), 1..16),
    ) {
        let empty = DomainLocks::new();
        let mut with_lock = DomainLocks::new();
        with_lock.insert(verb, expr);

        // No lock means always-passing, so adding any lock can only narrow or stay neutral.
        let added_effect = assess_effect(&empty, &with_lock, verb, &probes);
        prop_assert!(!added_effect.is_widening());

        // Removing any lock can only widen or stay neutral.
        let removed_effect = assess_effect(&with_lock, &empty, verb, &probes);
        prop_assert!(!removed_effect.is_narrowing());
    }
}
