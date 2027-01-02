//! Property-based integration tests for `id_caps::lock_diff`.
//!
//! Audits `diff_locks` ordering and reversal symmetry, `LockChange` metadata
//! helpers, `assess_effect` widening/narrowing/reversal algebra, and
//! `lock_or_pass` defaults.
//!
//! Refs #4403, Refs #25105.

use std::collections::BTreeSet;

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn arb_verb() -> BoxedStrategy<Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
    ]
    .boxed()
}

fn arb_role_name() -> BoxedStrategy<String> {
    prop_oneof![
        Just("member".to_owned()),
        Just("moderator".to_owned()),
        Just("builder".to_owned()),
        Just("guest".to_owned()),
    ]
    .boxed()
}

fn arb_leaf_expr() -> BoxedStrategy<LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_role_name().prop_map(LockExpr::Role),
    ]
    .boxed()
}

fn arb_lock_expr() -> BoxedStrategy<LockExpr> {
    prop_oneof![
        3 => arb_leaf_expr(),
        2 => prop::collection::vec(arb_leaf_expr(), 1..=3).prop_map(LockExpr::AllOf),
        2 => prop::collection::vec(arb_leaf_expr(), 1..=3).prop_map(LockExpr::AnyOf),
    ]
    .boxed()
}

fn arb_domain_locks() -> BoxedStrategy<DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=4).boxed()
}

fn arb_probe() -> BoxedStrategy<AdmissionFacts> {
    prop::collection::btree_set(arb_role_name(), 0..=4)
        .prop_map(|roles: BTreeSet<String>| AdmissionFacts {
            roles,
            ..AdmissionFacts::default()
        })
        .boxed()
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
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn diff_locks_is_reflexive_sorted_and_antisymmetric(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());

        let forward = diff_locks(&before, &after);
        let reverse = diff_locks(&after, &before);

        // Strictly increasing verb order
        for pair in forward.windows(2) {
            prop_assert!(pair[0].verb() < pair[1].verb());
        }

        // Exact reversal symmetry
        let expected_reverse: Vec<LockChange> = forward.iter().map(invert_change).collect();
        prop_assert_eq!(reverse, expected_reverse);

        // Predicates and node/depth accessors match variants
        for change in &forward {
            let v = change.verb();
            let flags = [change.is_added(), change.is_removed(), change.is_changed()];
            prop_assert_eq!(flags.into_iter().filter(|&b| b).count(), 1);
            match change {
                LockChange::Added { nodes, depth, .. } => {
                    prop_assert_eq!(change.kind_name(), "added");
                    prop_assert_eq!(change.before_nodes(), None);
                    prop_assert_eq!(change.after_nodes(), Some(*nodes));
                    prop_assert_eq!(change.before_depth(), None);
                    prop_assert_eq!(change.after_depth(), Some(*depth));
                    prop_assert!(before.get(&v).is_none());
                    prop_assert!(after.get(&v).is_some());
                }
                LockChange::Removed { nodes, depth, .. } => {
                    prop_assert_eq!(change.kind_name(), "removed");
                    prop_assert_eq!(change.before_nodes(), Some(*nodes));
                    prop_assert_eq!(change.after_nodes(), None);
                    prop_assert_eq!(change.before_depth(), Some(*depth));
                    prop_assert_eq!(change.after_depth(), None);
                    prop_assert!(before.get(&v).is_some());
                    prop_assert!(after.get(&v).is_none());
                }
                LockChange::Changed {
                    before_nodes,
                    after_nodes,
                    before_depth,
                    after_depth,
                    ..
                } => {
                    prop_assert_eq!(change.kind_name(), "changed");
                    prop_assert_eq!(change.before_nodes(), Some(*before_nodes));
                    prop_assert_eq!(change.after_nodes(), Some(*after_nodes));
                    prop_assert_eq!(change.before_depth(), Some(*before_depth));
                    prop_assert_eq!(change.after_depth(), Some(*after_depth));
                    prop_assert_ne!(before.get(&v), after.get(&v));
                }
            }
        }
    }

    #[test]
    fn assess_effect_obeys_neutral_reversal_and_boundary_monotonicity(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_probe(), 0..=8),
    ) {
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&before, &after, verb, &[]), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        prop_assert_eq!(rev, invert_effect(fwd));

        // Predicate consistency
        prop_assert_eq!(fwd.is_neutral(), !fwd.is_widening() && !fwd.is_narrowing());
        match fwd {
            LockEffect::Widens => prop_assert_eq!(fwd.as_str(), "widens"),
            LockEffect::Narrows => prop_assert_eq!(fwd.as_str(), "narrows"),
            LockEffect::Mixed => prop_assert_eq!(fwd.as_str(), "mixed"),
            LockEffect::Neutral => prop_assert_eq!(fwd.as_str(), "neutral"),
        }

        // Adding a lock onto an unlocked verb can never widen
        if !before.contains_key(&verb) {
            prop_assert!(!fwd.is_widening());
        }
        // Removing a lock to unlocked can never narrow
        if !after.contains_key(&verb) {
            prop_assert!(!fwd.is_narrowing());
        }
    }

    #[test]
    fn lock_or_pass_defaults_to_const_true_when_absent(
        locks in arb_domain_locks(),
        verb in arb_verb(),
    ) {
        let expr = lock_or_pass(&locks, verb);
        match locks.get(&verb) {
            Some(expected) => prop_assert_eq!(&expr, expected),
            None => prop_assert_eq!(expr, LockExpr::Const(true)),
        }
    }
}
