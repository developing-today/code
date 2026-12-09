#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    check_declared, embed_levels, integrate_levels, AppLevel, CapSource, DeclaredLevel,
    InputClass, DECLARED_LEVEL_UNCOVERED,
};

#[test]
fn input_class_ranks_are_strictly_ordered() {
    assert_eq!(InputClass::Declared.rank(), 1);
    assert_eq!(InputClass::Journal.rank(), 2);
    assert_eq!(InputClass::GraphSnapshot.rank(), 3);
    assert_eq!(InputClass::ExternalCaptures.rank(), 4);
    assert_eq!(InputClass::PhaseRecords.rank(), 5);
    assert_eq!(CapSource::Pure.input_class(), None);
    assert_eq!(CapSource::WorldLocal.input_class(), Some(InputClass::Journal));
}

#[test]
fn app_level_union_and_integrate_preserve_monotonic_rank() {
    let pure = AppLevel::pure();
    assert_eq!(pure.rank(), None);
    assert!(pure.certified);

    let journal = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    let ext = AppLevel {
        classes: BTreeSet::from([InputClass::ExternalCaptures]),
        outward: true,
        certified: true,
    };
    let merged = integrate_levels(&journal, &ext);
    assert_eq!(merged.rank(), Some(4));
    assert!(merged.outward);
    assert!(merged.covers(&journal));
    assert!(!journal.covers(&merged));
}

#[test]
fn check_declared_refuses_uncovered_classes_and_outward_flag() {
    let derived = AppLevel {
        classes: BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures]),
        outward: true,
        certified: true,
    };
    let declared = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
    };
    let refusal = check_declared(&declared, &derived).unwrap_err();
    assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
    assert!(refusal.missing.contains(&InputClass::ExternalCaptures));
    assert!(refusal.missing_outward);

    let embed = embed_levels(AppLevel::pure(), vec![derived]);
    assert_eq!(embed.rank_vector(), vec![None, Some(4)]);
    assert!(embed.all_certified());
}
