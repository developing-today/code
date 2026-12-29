#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::cap_class::{CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_NET_OUT};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn compare_and_uncomputable_diff_trigger_semantics() {
    let baseline = BTreeSet::from([CLASS_CHAT_READ]);
    let same = BTreeSet::from([CLASS_CHAT_READ]);
    assert!(!compare(&baseline, &same).triggers());

    let expanded = BTreeSet::from([CLASS_CHAT_READ, CLASS_NET_OUT]);
    let diff = compare(&baseline, &expanded);
    assert!(diff.triggers());
    assert!(diff.new_classes.iter().any(|c| c == CLASS_NET_OUT));

    let uncomp = uncomputable_diff();
    assert!(uncomp.triggers());
    assert!(!uncomp.new_classes.is_empty());
}

#[test]
fn subsumes_covered_by_and_maximal_classes_are_consistent() {
    assert!(subsumes(CLASS_CHAT_READ, CLASS_CHAT_READ));
    let base = BTreeSet::from([CLASS_CHAT_READ, CLASS_CHAT_WRITE]);
    assert!(covered_by(&base, CLASS_CHAT_READ));
    assert!(!covered_by(&base, CLASS_NET_OUT));

    let max = maximal_classes(&base);
    assert!(!max.is_empty());
    for c in &max {
        assert!(base.contains(c));
    }

    let declared = BTreeSet::from(["chat.post".to_owned()]);
    let optional = BTreeSet::new();
    let msgs = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    assert!(!msgs.is_empty());
}
