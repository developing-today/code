#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_CHAT_READ, CLASS_NET_OUT, CLASS_UNKNOWN, CLASS_WORLD_PRESENCE};
use id_caps::cap_diff::{compare, covered_by, maximal_classes, subsumes, uncomputable_diff};

#[test]
fn subsumption_is_reflexive_and_covered_by_respects_baseline() {
    assert!(subsumes(CLASS_CHAT_READ, CLASS_CHAT_READ));
    assert!(subsumes(CLASS_NET_OUT, CLASS_NET_OUT));

    let baseline = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    assert!(covered_by(&baseline, CLASS_CHAT_READ));
    assert!(!covered_by(&baseline, CLASS_NET_OUT));
}

#[test]
fn compare_triggers_only_on_uncovered_classes() {
    let baseline = BTreeSet::from([CLASS_CHAT_READ, CLASS_WORLD_PRESENCE]);
    let narrowed = BTreeSet::from([CLASS_CHAT_READ]);
    let same_diff = compare(&baseline, &narrowed);
    assert!(!same_diff.triggers());
    assert!(same_diff.new_classes.is_empty());

    let expanded = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let widened_diff = compare(&baseline, &expanded);
    assert!(widened_diff.triggers());
    assert_eq!(widened_diff.new_classes, vec![CLASS_NET_OUT.to_string()]);
}

#[test]
fn maximal_classes_and_uncomputable_diff_fail_closed() {
    let set = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let max = maximal_classes(&set);
    assert!(max.contains(CLASS_CHAT_READ));
    assert!(max.contains(CLASS_NET_OUT));

    let uncomputable = uncomputable_diff();
    assert!(uncomputable.triggers());
    assert!(uncomputable.new_classes.iter().any(|c| c == CLASS_UNKNOWN));
}
