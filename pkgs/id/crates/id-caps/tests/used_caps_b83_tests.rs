#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;

#[test]
fn empty_certified_used_caps_is_certified_pure() {
    let uc = UsedCaps::new(BTreeSet::new(), true);
    assert!(uc.used().is_empty());
    assert!(uc.certified());
    assert!(uc.is_certified_pure());

    let partition = uc.partition_by_purity();
    assert!(partition.certified);
    assert!(partition.certified_pure);
    assert!(partition.used_pure.is_empty());
    assert!(partition.used_impure.is_empty());
}

#[test]
fn uncertified_used_caps_is_never_certified_pure() {
    let uc = UsedCaps::new(BTreeSet::new(), false);
    assert!(!uc.certified());
    assert!(!uc.is_certified_pure());

    let partition = uc.partition_by_purity();
    assert!(!partition.certified);
    assert!(!partition.certified_pure);
}

#[test]
fn used_caps_tracks_entry_points_and_partial_flag() {
    let uc = UsedCaps::new(BTreeSet::from(["chat.post".to_owned()]), true);
    assert!(uc.used().contains("chat.post"));
    assert!(!uc.partial());
    assert!(uc.unreachable_refs().is_empty());
    assert!(uc.entry_points().is_empty());
}
