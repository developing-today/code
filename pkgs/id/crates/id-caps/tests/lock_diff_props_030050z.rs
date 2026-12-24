#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! Property-based tests for `id_caps::lock_diff`.
//!
//! Verifies structural diff ordering, symmetry, node/depth accounting,
//! admission-effect reflexivity/symmetry, `Const(true)` open-default
//! equivalence, logical monotonicity under `AllOf`/`AnyOf` extensions and
//! permutations, and fail-closed indirect-lock behavior under `NoLocks`.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, LockRef, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop_oneof![
        Just(Verb::Enter),
        Just(Verb::Use),
        Just(Verb::Speak),
        Just(Verb::Build),
        Just(Verb::Delegate),
    ]
}

fn arb_name() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("member".to_string()),
        Just("moderator".to_string()),
        Just("builder".to_string()),
        Just("guest".to_string()),
        Just("muted".to_string()),
        Just("vip".to_string()),
    ]
}

fn arb_leaf_lock() -> impl Strategy<Value = LockExpr> {
    prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_name().prop_map(LockExpr::Role),
        arb_name().prop_map(LockExpr::Tag),
        (arb_name(), arb_verb()).prop_map(|(domain, verb)| {
            LockExpr::Lock(LockRef { domain, verb })
        }),
    ]
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    arb_leaf_lock().prop_recursive(3, 16, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..=4).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner.clone(), 0..=4).prop_map(LockExpr::AnyOf),
            inner.prop_map(|child| LockExpr::Not(Box::new(child))),
        ]
    })
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=5)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(arb_name(), 0..=4),
        prop::collection::btree_set(arb_name(), 0..=4),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            roles,
            tags,
            ..AdmissionFacts::default()
        })
}

fn arb_probes() -> impl Strategy<Value = Vec<AdmissionFacts>> {
    prop::collection::vec(arb_facts(), 0..=8)
}

proptest! {
    #[test]
    fn diff_locks_reflexive_empty_and_strictly_sorted_in_verb_order(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        prop_assert!(diff_locks(&before, &before).is_empty());
        prop_assert!(diff_locks(&after, &after).is_empty());

        let diff = diff_locks(&before, &after);
        let verbs: Vec<Verb> = diff.iter().map(LockChange::verb).collect();
        for pair in verbs.windows(2) {
            prop_assert!(pair[0] < pair[1], "diff verbs must be strictly sorted");
        }

        for change in &diff {
            match change {
                LockChange::Added { verb, nodes, depth } => {
                    prop_assert!(!before.contains_key(verb));
                    prop_assert!(after.contains_key(verb));
                    if let Some(lock) = after.get(verb) {
                        prop_assert_eq!(*nodes, lock.node_count());
                        prop_assert_eq!(*depth, lock.depth());
                    }
                }
                LockChange::Removed { verb, nodes, depth } => {
                    prop_assert!(!after.contains_key(verb));
                    prop_assert!(before.contains_key(verb));
                    if let Some(lock) = before.get(verb) {
                        prop_assert_eq!(*nodes, lock.node_count());
                        prop_assert_eq!(*depth, lock.depth());
                    }
                }
                LockChange::Changed {
                    verb,
                    before_nodes,
                    after_nodes,
                    before_depth,
                    after_depth,
                } => {
                    prop_assert!(before.contains_key(verb));
                    prop_assert!(after.contains_key(verb));
                    if let (Some(old), Some(new)) = (before.get(verb), after.get(verb)) {
                        prop_assert_ne!(old, new);
                        prop_assert_eq!(*before_nodes, old.node_count());
                        prop_assert_eq!(*after_nodes, new.node_count());
                        prop_assert_eq!(*before_depth, old.depth());
                        prop_assert_eq!(*after_depth, new.depth());
                    }
                }
            }
        }
    }

    #[test]
    fn diff_locks_symmetry_swaps_added_removed_and_counts(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        let forward = diff_locks(&before, &after);
        let reverse = diff_locks(&after, &before);
        prop_assert_eq!(forward.len(), reverse.len());

        for (fwd, rev) in forward.iter().zip(reverse.iter()) {
            prop_assert_eq!(fwd.verb(), rev.verb());
            match (fwd, rev) {
                (
                    LockChange::Added { verb: v1, nodes: n1, depth: d1 },
                    LockChange::Removed { verb: v2, nodes: n2, depth: d2 },
                )
                | (
                    LockChange::Removed { verb: v1, nodes: n1, depth: d1 },
                    LockChange::Added { verb: v2, nodes: n2, depth: d2 },
                ) => {
                    prop_assert_eq!(v1, v2);
                    prop_assert_eq!(n1, n2);
                    prop_assert_eq!(d1, d2);
                }
                (
                    LockChange::Changed {
                        verb: v1,
                        before_nodes: bn1,
                        after_nodes: an1,
                        before_depth: bd1,
                        after_depth: ad1,
                    },
                    LockChange::Changed {
                        verb: v2,
                        before_nodes: bn2,
                        after_nodes: an2,
                        before_depth: bd2,
                        after_depth: ad2,
                    },
                ) => {
                    prop_assert_eq!(v1, v2);
                    prop_assert_eq!(bn1, an2);
                    prop_assert_eq!(an1, bn2);
                    prop_assert_eq!(bd1, ad2);
                    prop_assert_eq!(ad1, bd2);
                }
                _ => prop_assert!(false, "asymmetric LockChange pair: {fwd:?} vs {rev:?}"),
            }
        }
    }

    #[test]
    fn assess_effect_reflexivity_symmetry_and_empty_probes(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in arb_probes(),
    ) {
        prop_assert_eq!(assess_effect(&before, &before, verb, &probes), LockEffect::Neutral);
        prop_assert_eq!(assess_effect(&before, &after, verb, &[]), LockEffect::Neutral);

        let fwd = assess_effect(&before, &after, verb, &probes);
        let rev = assess_effect(&after, &before, verb, &probes);
        let expected_rev = match fwd {
            LockEffect::Widens => LockEffect::Narrows,
            LockEffect::Narrows => LockEffect::Widens,
            LockEffect::Mixed => LockEffect::Mixed,
            LockEffect::Neutral => LockEffect::Neutral,
        };
        prop_assert_eq!(rev, expected_rev);
    }

    #[test]
    fn missing_lock_is_semantically_equivalent_to_const_true(
        mut locks in arb_domain_locks(),
        verb in arb_verb(),
        probes in arb_probes(),
    ) {
        locks.remove(&verb);
        prop_assert_eq!(lock_or_pass(&locks, verb), LockExpr::Const(true));

        let mut with_const_true = locks.clone();
        with_const_true.insert(verb, LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&with_const_true, verb), LockExpr::Const(true));
        prop_assert_eq!(
            assess_effect(&locks, &with_const_true, verb, &probes),
            LockEffect::Neutral
        );
    }

    #[test]
    fn all_of_narrows_any_of_widens_and_reordering_is_neutral(
        base in arb_lock_expr(),
        extra in arb_lock_expr(),
        verb in arb_verb(),
        probes in arb_probes(),
    ) {
        let mut before = BTreeMap::new();
        before.insert(verb, base.clone());

        let mut narrower = BTreeMap::new();
        narrower.insert(verb, LockExpr::AllOf(vec![base.clone(), extra.clone()]));
        let narrow_effect = assess_effect(&before, &narrower, verb, &probes);
        prop_assert!(matches!(narrow_effect, LockEffect::Narrows | LockEffect::Neutral));

        let mut wider = BTreeMap::new();
        wider.insert(verb, LockExpr::AnyOf(vec![base.clone(), extra.clone()]));
        let wide_effect = assess_effect(&before, &wider, verb, &probes);
        prop_assert!(matches!(wide_effect, LockEffect::Widens | LockEffect::Neutral));

        let mut reordered_all = BTreeMap::new();
        reordered_all.insert(verb, LockExpr::AllOf(vec![extra.clone(), base.clone()]));
        prop_assert_eq!(
            assess_effect(&narrower, &reordered_all, verb, &probes),
            LockEffect::Neutral
        );

        let mut reordered_any = BTreeMap::new();
        reordered_any.insert(verb, LockExpr::AnyOf(vec![extra, base]));
        prop_assert_eq!(
            assess_effect(&wider, &reordered_any, verb, &probes),
            LockEffect::Neutral
        );
    }

    #[test]
    fn indirect_lock_fails_closed_under_no_locks_resolver(
        domain in arb_name(),
        target_verb in arb_verb(),
        verb in arb_verb(),
        probes in arb_probes(),
    ) {
        let open: DomainLocks = BTreeMap::new();
        let mut closed_const = BTreeMap::new();
        closed_const.insert(verb, LockExpr::Const(false));

        let mut indirect = BTreeMap::new();
        indirect.insert(
            verb,
            LockExpr::Lock(LockRef {
                domain,
                verb: target_verb,
            }),
        );

        let from_open = assess_effect(&open, &indirect, verb, &probes);
        if probes.is_empty() {
            prop_assert_eq!(from_open, LockEffect::Neutral);
        } else {
            prop_assert_eq!(from_open, LockEffect::Narrows);
        }
        prop_assert_eq!(
            assess_effect(&closed_const, &indirect, verb, &probes),
            LockEffect::Neutral
        );
    }

    #[test]
    fn lock_or_pass_returns_present_lock_verbatim(
        lock in arb_lock_expr(),
        verb in arb_verb(),
    ) {
        let mut set = BTreeMap::new();
        set.insert(verb, lock.clone());
        prop_assert_eq!(lock_or_pass(&set, verb), lock);

        let mut roles = BTreeSet::new();
        roles.insert("member".to_string());
        let probe = AdmissionFacts {
            roles,
            ..AdmissionFacts::default()
        };
        prop_assert_eq!(assess_effect(&set, &set, verb, &[probe]), LockEffect::Neutral);
    }
}
