//! Property-based tests for `cap_diff` and `cap_class` invariants.
//!
//! Covers:
//! - `cap_class`: lookup/resolution consistency (`cap_class`, `resolve_cap_class`,
//!   `is_known_cap_class`, `UNKNOWN_CAP_CLASS` fallback, `CLASS_NONE` / `CLASS_UNKNOWN`
//!   predicates, and `PROVIDER_REGISTRY.class_for_name`).
//! - `cap_diff`: reflexivity of `subsumes`, idempotence of `compare(s, s)` (silent),
//!   monotonicity of `covered_by`, `maximal_classes` subset/idempotence properties,
//!   and `uncomputable_diff` fail-closed triggers.

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CAP_CLASSES, CLASS_NONE, CLASS_UNKNOWN, UNKNOWN_CAP_CLASS, cap_class, is_known_cap_class,
    resolve_cap_class,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};
use id_caps::world_caps::PROVIDER_REGISTRY;
use proptest::prelude::*;

fn known_class_strategy() -> impl Strategy<Value = &'static str> {
    (0..CAP_CLASSES.len()).prop_map(|idx| CAP_CLASSES[idx].id)
}

fn unknown_class_strategy() -> impl Strategy<Value = String> {
    "bogus\\.class\\.[a-z]{3,10}"
}

proptest! {
    #[test]
    fn cap_class_table_lookup_and_resolution_are_consistent(
        known_id in known_class_strategy(),
        unknown_id in unknown_class_strategy(),
    ) {
        prop_assert!(is_known_cap_class(known_id));
        let found = match cap_class(known_id) {
            Some(c) => c,
            None => return Err(TestCaseError::fail("known class missing from cap_class()")),
        };
        prop_assert_eq!(found.id, known_id);
        prop_assert_eq!(resolve_cap_class(known_id).id, known_id);
        prop_assert_eq!(found.is_none(), known_id == CLASS_NONE);
        prop_assert_eq!(found.is_unknown(), known_id == CLASS_UNKNOWN);

        prop_assert!(!is_known_cap_class(&unknown_id));
        prop_assert!(cap_class(&unknown_id).is_none());
        let fallback = resolve_cap_class(&unknown_id);
        prop_assert_eq!(fallback.id, UNKNOWN_CAP_CLASS.id);
        prop_assert!(fallback.is_unknown());
        prop_assert_eq!(PROVIDER_REGISTRY.class_for_name(&unknown_id).id, UNKNOWN_CAP_CLASS.id);
    }

    #[test]
    fn subsumes_is_reflexive_and_compare_is_silent_on_identical_sets(
        items in proptest::collection::btree_set(known_class_strategy(), 0..8),
    ) {
        for &cls in &items {
            prop_assert!(subsumes(cls, cls));
            prop_assert!(covered_by(&items, cls));
        }
        let diff = compare(&items, &items);
        prop_assert!(diff.is_silent());
        prop_assert!(!diff.triggers());
        prop_assert_eq!(diff.len(), 0);
        prop_assert!(!diff.has_unknown());
    }

    #[test]
    fn maximal_classes_is_subset_and_idempotent(
        items in proptest::collection::btree_set(known_class_strategy(), 0..8),
    ) {
        let max1 = maximal_classes(&items);
        prop_assert!(max1.is_subset(&items));
        let max2 = maximal_classes(&max1);
        prop_assert_eq!(max1.clone(), max2);

        // Every original item is covered by the maximal set.
        for &cls in &items {
            prop_assert!(covered_by(&max1, cls));
        }
    }

    #[test]
    fn compare_subset_is_silent_and_uncomputable_diff_triggers(
        base in proptest::collection::btree_set(known_class_strategy(), 0..8),
        extra in known_class_strategy(),
    ) {
        let mut superset = base.clone();
        superset.insert(extra);

        // Narrowing from superset -> base never triggers.
        let narrowed = compare(&superset, &base);
        prop_assert!(narrowed.is_silent());
        prop_assert!(!narrowed.triggers());

        let uncomp = uncomputable_diff();
        prop_assert!(uncomp.triggers());
        prop_assert!(!uncomp.is_silent());
        prop_assert!(uncomp.has_unknown());
        prop_assert!(uncomp.contains(CLASS_UNKNOWN));
    }
}
