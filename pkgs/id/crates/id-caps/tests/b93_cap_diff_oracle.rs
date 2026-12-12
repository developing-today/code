#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::cap_class::{
    CLASS_CHAT_READ, CLASS_CHAT_WRITE, CLASS_DEVICE_MICROPHONE, CLASS_DEVICE_MICROPHONE_CAPTURE,
    CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX, CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE,
    CLASS_LAYOUT_PAGES, CLASS_NET_OUT, CLASS_NONE, CLASS_UNKNOWN,
};
use id_caps::cap_diff::{
    compare, covered_by, maximal_classes, message_set, subsumes, uncomputable_diff,
};
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn subsumption_order_covers_declared_hierarchies_and_host_narrowing() {
    assert!(subsumes(CLASS_FS_READ_ARBITRARY, CLASS_FS_SANDBOX));
    assert!(!subsumes(CLASS_FS_SANDBOX, CLASS_FS_READ_ARBITRARY));
    assert!(subsumes(
        CLASS_DEVICE_MICROPHONE_CAPTURE,
        CLASS_DEVICE_MICROPHONE
    ));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGES));
    assert!(subsumes(CLASS_LAYOUT_BACKGROUND, CLASS_LAYOUT_PAGE));
    assert!(subsumes(CLASS_NET_OUT, "net.host.example.com"));
    assert!(!subsumes(CLASS_NET_OUT, "net.host."));
    assert!(subsumes(CLASS_CHAT_READ, CLASS_NONE));
    assert!(!subsumes(CLASS_CHAT_READ, CLASS_CHAT_WRITE));
}

#[test]
fn maximal_classes_and_compare_collapse_subsumed_entries() {
    let raw = BTreeSet::from([
        CLASS_LAYOUT_PAGE,
        CLASS_LAYOUT_PAGES,
        CLASS_LAYOUT_BACKGROUND,
        CLASS_CHAT_READ,
    ]);
    let max = maximal_classes(&raw);
    assert_eq!(
        max,
        BTreeSet::from([CLASS_LAYOUT_BACKGROUND, CLASS_CHAT_READ])
    );

    let baseline = BTreeSet::from([CLASS_FS_READ_ARBITRARY, CLASS_NET_OUT]);
    assert!(covered_by(&baseline, CLASS_FS_SANDBOX));
    assert!(covered_by(&baseline, "net.host.api.example.com"));

    let narrowed = BTreeSet::from([CLASS_FS_SANDBOX, "net.host.api.example.com"]);
    assert!(!compare(&baseline, &narrowed).triggers());

    let expanded = BTreeSet::from([CLASS_FS_SANDBOX, CLASS_CHAT_WRITE]);
    let diff = compare(&baseline, &expanded);
    assert!(diff.triggers());
    assert_eq!(diff.new_classes, vec![CLASS_CHAT_WRITE.to_owned()]);
}

#[test]
fn message_set_excludes_optional_and_fails_closed_for_unknown() {
    let declared = BTreeSet::from([
        "unregistered.cap.name".to_owned(),
        "optional.ignored.cap".to_owned(),
    ]);
    let optional = BTreeSet::from(["optional.ignored.cap".to_owned()]);
    let set = message_set(&PROVIDER_REGISTRY, &declared, &optional);
    assert!(set.contains(CLASS_UNKNOWN));

    let uncomp = uncomputable_diff();
    assert!(uncomp.triggers());
    assert_eq!(uncomp.new_classes, vec![CLASS_UNKNOWN.to_owned()]);
}
