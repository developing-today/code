//! Property-based tests for [`id_caps::lock_diff`] (Run `190006z`).
//!
//! Verifies `diff_locks` reflexivity, strict verb ordering, accessor
//! consistency, swap duality, `assess_effect` reflexivity/duality/permutation
//! invariance/monotonicity, and `lock_or_pass` equivalence.

use std::collections::{BTreeMap, BTreeSet};

use id_caps::admission_lock::{AdmissionFacts, DomainLocks, LockExpr, Verb};
use id_caps::lock_diff::{LockChange, LockEffect, assess_effect, diff_locks, lock_or_pass};
use proptest::prelude::*;

fn arb_verb() -> impl Strategy<Value = Verb> {
    prop::sample::select(Verb::ALL.to_vec())
}

fn arb_ident() -> impl Strategy<Value = String> {
    prop::sample::select(vec![
        "member".to_owned(),
        "mod".to_owned(),
        "builder".to_owned(),
        "guest".to_owned(),
        "muted".to_owned(),
        "vip".to_owned(),
    ])
}

fn arb_lock_expr() -> impl Strategy<Value = LockExpr> {
    let leaf = prop_oneof![
        any::<bool>().prop_map(LockExpr::Const),
        arb_ident().prop_map(LockExpr::Role),
        arb_ident().prop_map(LockExpr::Tag),
    ];

    leaf.prop_recursive(2, 12, 3, |inner| {
        prop_oneof![
            inner.clone().prop_map(|e| LockExpr::Not(Box::new(e))),
            prop::collection::vec(inner.clone(), 0..=3).prop_map(LockExpr::AllOf),
            prop::collection::vec(inner, 0..=3).prop_map(LockExpr::AnyOf),
        ]
    })
}

fn arb_domain_locks() -> impl Strategy<Value = DomainLocks> {
    prop::collection::btree_map(arb_verb(), arb_lock_expr(), 0..=5)
}

fn arb_facts() -> impl Strategy<Value = AdmissionFacts> {
    (
        prop::collection::btree_set(arb_ident(), 0..=4),
        prop::collection::btree_set(arb_ident(), 0..=4),
    )
        .prop_map(|(roles, tags)| AdmissionFacts {
            roles,
            tags,
            ..AdmissionFacts::default()
        })
}

proptest! {
    #[test]
    fn diff_locks_reflexive_is_empty(locks in arb_domain_locks()) {
        prop_assert!(diff_locks(&locks, &locks).is_empty());
    }

    #[test]
    fn diff_locks_ordering_and_accessor_invariants(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        let changes = diff_locks(&before, &after);

        // Strictly increasing verb order (implies uniqueness).
        for pair in changes.windows(2) {
            let (Some(a), Some(b)) = (pair.first(), pair.get(1)) else {
                return Err(TestCaseError::fail("window of size 2 missing element"));
            };
            prop_assert!(a.verb() < b.verb());
        }

        let by_verb: BTreeMap<Verb, &LockChange> =
            changes.iter().map(|c| (c.verb(), c)).collect();

        for verb in Verb::ALL {
            match (before.get(&verb), after.get(&verb)) {
                (None, None) => {
                    prop_assert!(!by_verb.contains_key(&verb));
                }
                (Some(b), Some(a)) if b == a => {
                    prop_assert!(!by_verb.contains_key(&verb));
                }
                (None, Some(a)) => {
                    let Some(change) = by_verb.get(&verb) else {
                        return Err(TestCaseError::fail("missing Added change"));
                    };
                    prop_assert!(change.is_added());
                    prop_assert!(!change.is_removed());
                    prop_assert!(!change.is_changed());
                    prop_assert_eq!(change.kind_name(), "added");
                    prop_assert_eq!(change.before_nodes(), None);
                    prop_assert_eq!(change.before_depth(), None);
                    prop_assert_eq!(change.after_nodes(), Some(a.node_count()));
                    prop_assert_eq!(change.after_depth(), Some(a.depth()));
                }
                (Some(b), None) => {
                    let Some(change) = by_verb.get(&verb) else {
                        return Err(TestCaseError::fail("missing Removed change"));
                    };
                    prop_assert!(change.is_removed());
                    prop_assert!(!change.is_added());
                    prop_assert!(!change.is_changed());
                    prop_assert_eq!(change.kind_name(), "removed");
                    prop_assert_eq!(change.before_nodes(), Some(b.node_count()));
                    prop_assert_eq!(change.before_depth(), Some(b.depth()));
                    prop_assert_eq!(change.after_nodes(), None);
                    prop_assert_eq!(change.after_depth(), None);
                }
                (Some(b), Some(a)) => {
                    let Some(change) = by_verb.get(&verb) else {
                        return Err(TestCaseError::fail("missing Changed change"));
                    };
                    prop_assert!(change.is_changed());
                    prop_assert!(!change.is_added());
                    prop_assert!(!change.is_removed());
                    prop_assert_eq!(change.kind_name(), "changed");
                    prop_assert_eq!(change.before_nodes(), Some(b.node_count()));
                    prop_assert_eq!(change.before_depth(), Some(b.depth()));
                    prop_assert_eq!(change.after_nodes(), Some(a.node_count()));
                    prop_assert_eq!(change.after_depth(), Some(a.depth()));
                }
            }
        }
    }

    #[test]
    fn diff_locks_swap_duality(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
    ) {
        let fwd = diff_locks(&before, &after);
        let rev = diff_locks(&after, &before);
        prop_assert_eq!(fwd.len(), rev.len());

        for (f, r) in fwd.iter().zip(rev.iter()) {
            prop_assert_eq!(f.verb(), r.verb());
            prop_assert_eq!(f.before_nodes(), r.after_nodes());
            prop_assert_eq!(f.after_nodes(), r.before_nodes());
            prop_assert_eq!(f.before_depth(), r.after_depth());
            prop_assert_eq!(f.after_depth(), r.before_depth());
            match (f, r) {
                (LockChange::Added { .. }, LockChange::Removed { .. })
                | (LockChange::Removed { .. }, LockChange::Added { .. })
                | (LockChange::Changed { .. }, LockChange::Changed { .. }) => {}
                _ => {
                    return Err(TestCaseError::fail(
                        "swap duality violated between forward and reverse LockChange",
                    ));
                }
            }
        }
    }

    #[test]
    fn assess_effect_reflexive_empty_and_swap_duality(
        before in arb_domain_locks(),
        after in arb_domain_locks(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..=12),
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

        // Reversed probe order must produce the exact same effect.
        let mut reversed_probes = probes;
        reversed_probes.reverse();
        prop_assert_eq!(assess_effect(&before, &after, verb, &reversed_probes), fwd);

        // Predicate & label consistency.
        match fwd {
            LockEffect::Widens => {
                prop_assert!(fwd.is_widening());
                prop_assert!(!fwd.is_narrowing());
                prop_assert!(!fwd.is_neutral());
                prop_assert_eq!(fwd.as_str(), "widens");
            }
            LockEffect::Narrows => {
                prop_assert!(!fwd.is_widening());
                prop_assert!(fwd.is_narrowing());
                prop_assert!(!fwd.is_neutral());
                prop_assert_eq!(fwd.as_str(), "narrows");
            }
            LockEffect::Mixed => {
                prop_assert!(fwd.is_widening());
                prop_assert!(fwd.is_narrowing());
                prop_assert!(!fwd.is_neutral());
                prop_assert_eq!(fwd.as_str(), "mixed");
            }
            LockEffect::Neutral => {
                prop_assert!(!fwd.is_widening());
                prop_assert!(!fwd.is_narrowing());
                prop_assert!(fwd.is_neutral());
                prop_assert_eq!(fwd.as_str(), "neutral");
            }
        }
    }

    #[test]
    fn adding_or_removing_lock_is_monotonic_and_lock_or_pass_matches(
        expr in arb_lock_expr(),
        verb in arb_verb(),
        probes in prop::collection::vec(arb_facts(), 0..=12),
    ) {
        let empty: DomainLocks = BTreeMap::new();
        let mut with_lock: DomainLocks = BTreeMap::new();
        with_lock.insert(verb, expr.clone());

        let mut explicit_pass: DomainLocks = BTreeMap::new();
        explicit_pass.insert(verb, LockExpr::Const(true));

        // Adding a lock over an unconstrained verb can never widen.
        let added_eff = assess_effect(&empty, &with_lock, verb, &probes);
        prop_assert!(!added_eff.is_widening());

        // Removing a lock to unconstrained can never narrow.
        let removed_eff = assess_effect(&with_lock, &empty, verb, &probes);
        prop_assert!(!removed_eff.is_narrowing());

        // Absent lock behaves identically to Const(true).
        prop_assert_eq!(lock_or_pass(&empty, verb), LockExpr::Const(true));
        prop_assert_eq!(lock_or_pass(&with_lock, verb), expr);
        prop_assert_eq!(
            assess_effect(&empty, &explicit_pass, verb, &probes),
            LockEffect::Neutral
        );
        prop_assert_eq!(
            assess_effect(&explicit_pass, &with_lock, verb, &probes),
            added_eff
        );
    }
}

#[test]
fn lock_effect_labels_are_distinct() {
    let labels: BTreeSet<&'static str> = [
        LockEffect::Widens.as_str(),
        LockEffect::Narrows.as_str(),
        LockEffect::Mixed.as_str(),
        LockEffect::Neutral.as_str(),
    ]
    .into_iter()
    .collect();
    assert_eq!(labels.len(), 4);
}
