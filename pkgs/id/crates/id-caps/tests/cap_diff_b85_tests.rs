#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_NET_OUT, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};

#[test]
fn reflexivity_and_non_subsumption_of_unrelated_classes() {
    assert!(subsumes(CLASS_CHAT_READ, CLASS_CHAT_READ));
    assert!(!subsumes(CLASS_CHAT_READ, CLASS_NET_OUT));

    let baseline = BTreeSet::from([CLASS_CHAT_READ]);
    assert!(covered_by(&baseline, CLASS_CHAT_READ));
    assert!(!covered_by(&baseline, CLASS_NET_OUT));
}

#[test]
fn compare_detects_new_classes_and_ignores_subset_narrowing() {
    let baseline = BTreeSet::from([CLASS_CHAT_READ, CLASS_CHAT_WRITE]);
    let narrowed = BTreeSet::from([CLASS_CHAT_READ]);
    let diff_narrow = compare(&baseline, &narrowed);
    assert!(!diff_narrow.triggers());
    assert!(diff_narrow.new_classes.is_empty());

    let widened = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let diff_wide = compare(&baseline, &widened);
    assert!(diff_wide.triggers());
    assert_eq!(diff_wide.new_classes, vec![CLASS_NET_OUT.to_owned()]);
}

#[test]
fn uncomputable_diff_always_triggers_and_maximal_preserves_independent_classes() {
    let u = uncomputable_diff();
    assert!(u.triggers());
    assert!(u.new_classes.iter().any(|c| c == CLASS_UNKNOWN));

    let set = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let max = maximal_classes(&set);
    assert_eq!(max, set);
}
