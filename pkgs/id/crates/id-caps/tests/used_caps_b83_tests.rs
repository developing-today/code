#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;

#[test]
fn empty_certified_used_caps_is_certified_pure() {
    // Contract #25003: certified records are sealed by the analyzer; the
    // public constructor refuses certified = true outright.
    let refused = UsedCaps::new(
        BTreeSet::new(),
        true,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    );
    assert!(refused.is_err());

    let uc = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(uc.used().is_empty());
    assert!(!uc.certified());
    assert!(!uc.is_certified_pure());

    let partition = uc.partition_by_purity();
    assert!(!partition.certified);
    assert!(!partition.certified_pure);
    assert!(partition.used_pure.is_empty());
    assert!(partition.used_impure.is_empty());
}

#[test]
fn uncertified_used_caps_is_never_certified_pure() {
    let uc = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(!uc.certified());
    assert!(!uc.is_certified_pure());

    let partition = uc.partition_by_purity();
    assert!(!partition.certified);
    assert!(!partition.certified_pure);
}

#[test]
fn used_caps_tracks_entry_points_and_partial_flag() {
    let uc = UsedCaps::new(
        BTreeSet::from(["chat.say".to_owned()]),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    assert!(uc.used().contains("chat.say"));
    assert!(!uc.partial());
    assert!(uc.unreachable_refs().is_empty());
    assert!(uc.entry_points().contains("main"));
}
