#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, subsumes, uncomputable_diff,
};

#[test]
fn subsumes_is_reflexive_and_covered_by_checks_baseline() {
    assert!(subsumes(CLASS_CHAT_READ, CLASS_CHAT_READ));
    assert!(subsumes(CLASS_CHAT_WRITE, CLASS_CHAT_WRITE));

    let baseline = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    assert!(covered_by(&baseline, CLASS_CHAT_READ));
    assert!(!covered_by(&baseline, CLASS_CHAT_WRITE));
}

#[test]
fn compare_triggers_only_on_uncovered_additions_never_on_removals() {
    let baseline = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    let narrowed = BTreeSet::from([CLASS_CHAT_READ]);
    let same = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    let expanded = BTreeSet::from([CLASS_CHAT_READ, CLASS_CHAT_WRITE]);

    assert!(!compare(&baseline, &narrowed).triggers());
    assert!(!compare(&baseline, &same).triggers());

    let diff = compare(&baseline, &expanded);
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_CHAT_WRITE.to_owned()]);
}

#[test]
fn uncomputable_diff_triggers_with_unknown_and_maximal_classes_preserves_incomparable() {
    let uncomp = uncomputable_diff();
    assert!(uncomp.triggers());
    assert_eq!(uncomp.new_classes, vec![CLASS_UNKNOWN.to_owned()]);

    let set = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    let max = maximal_classes(&set);
    assert!(max.contains(CLASS_CHAT_READ));
    assert!(max.contains(CLASS_WORLD_PRESENCE));
}
