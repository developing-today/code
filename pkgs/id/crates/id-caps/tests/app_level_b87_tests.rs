#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};

#[test]
fn input_class_ranks_are_strictly_ordered() {
    assert_eq!(InputClass::Declared.rank(), 1);
    assert_eq!(InputClass::Journal.rank(), 2);
    assert_eq!(InputClass::GraphSnapshot.rank(), 3);
    assert_eq!(InputClass::ExternalCaptures.rank(), 4);
    assert_eq!(InputClass::PhaseRecords.rank(), 5);
}

#[test]
fn source_of_classifies_pure_world_local_and_unknown_caps() {
    assert_eq!(source_of("Screen"), CapSource::Pure);
    assert_eq!(CapSource::Pure.input_class(), None);

    assert_eq!(source_of("time.now"), CapSource::WorldLocal);
    assert_eq!(CapSource::WorldLocal.input_class(), Some(InputClass::Journal));

    assert_eq!(source_of("nonexistent.cap.b87"), CapSource::Unknown);
    assert_eq!(CapSource::Unknown.input_class(), None);
}

#[test]
fn app_level_union_embed_integrate_and_declared_check() {
    let pure = AppLevel::pure();
    assert_eq!(pure.rank(), None);
    assert!(pure.certified);

    let journal = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    let integrated = integrate_levels(&pure, &journal);
    assert_eq!(integrated.rank(), Some(2));
    assert!(integrated.covers(&pure));
    assert!(!pure.covers(&integrated));

    let embedded = embed_levels(pure.clone(), vec![journal.clone()]);
    assert_eq!(embedded.rank_vector(), vec![None, Some(2)]);
    assert!(embedded.all_certified());

    let declared = DeclaredLevel {
        classes: BTreeSet::new(),
        outward: false,
    };
    let err = check_declared(&declared, &journal).unwrap_err();
    assert_eq!(err.code, DECLARED_LEVEL_UNCOVERED);
    assert!(err.missing.contains(&InputClass::Journal));
}
