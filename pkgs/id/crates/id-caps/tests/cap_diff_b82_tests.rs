#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_LOCATION, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn subsumption_and_maximal_classes_behavior() {
    assert!(subsumes(CLASS_CHAT_READ, CLASS_CHAT_READ));
    let baseline = BTreeSet::from([CLASS_CHAT_WRITE]);
    assert!(covered_by(&baseline, CLASS_CHAT_WRITE));
    assert!(!covered_by(&baseline, CLASS_DEVICE_LOCATION));

    let set = BTreeSet::from([CLASS_CHAT_READ, CLASS_DEVICE_LOCATION]);
    let max = maximal_classes(&set);
    assert!(max.contains(CLASS_DEVICE_LOCATION));
}

#[test]
fn compare_triggers_only_on_uncovered_classes() {
    let baseline = BTreeSet::from([CLASS_CHAT_READ]);
    let same = compare(&baseline, &BTreeSet::from([CLASS_CHAT_READ]));
    assert!(!same.triggers());
    assert!(same.new_classes.is_empty());

    let expanded = compare(
        &baseline,
        &BTreeSet::from([CLASS_CHAT_READ, CLASS_DEVICE_LOCATION]),
    );
    assert!(expanded.triggers());
    assert_eq!(expanded.new_classes, vec![CLASS_DEVICE_LOCATION]);
}

#[test]
fn uncomputable_diff_and_empty_message_set() {
    let uncomp = uncomputable_diff();
    assert!(uncomp.triggers());
    assert_eq!(uncomp.new_classes, vec![CLASS_UNKNOWN]);

    let empty = BTreeSet::new();
    assert!(message_set(&PROVIDER_REGISTRY, &empty, &empty).is_empty());
}
