#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};

#[test]
fn input_class_ranks_and_cap_source_mapping() {
    assert_eq!(InputClass::Declared.rank(), 1);
    assert_eq!(InputClass::Journal.rank(), 2);
    assert_eq!(InputClass::GraphSnapshot.rank(), 3);
    assert_eq!(InputClass::ExternalCaptures.rank(), 4);
    assert_eq!(InputClass::PhaseRecords.rank(), 5);

    assert_eq!(CapSource::Pure.input_class(), None);
    assert_eq!(
        CapSource::WorldLocal.input_class(),
        Some(InputClass::Journal)
    );
    assert_eq!(
        CapSource::ClientDevice.input_class(),
        Some(InputClass::ExternalCaptures)
    );
    assert_eq!(
        CapSource::OtherApp.input_class(),
        Some(InputClass::PhaseRecords)
    );
    assert_eq!(source_of("Screen"), CapSource::Pure);
    assert_eq!(source_of("totally.unknown.cap"), CapSource::Unknown);
}

#[test]
fn app_level_pure_union_and_covers() {
    let pure = AppLevel::pure();
    assert_eq!(pure.rank(), Some(0));

    let journal = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    assert_eq!(journal.rank(), Some(2));
    assert!(journal.covers(&pure));
    assert!(!pure.covers(&journal));

    let integrated = integrate_levels(&pure, &journal);
    assert_eq!(integrated, journal);
}

#[test]
fn embed_levels_and_check_declared_refusal() {
    assert_eq!(DECLARED_LEVEL_UNCOVERED, "declared_level_uncovered");
    let pure = AppLevel::pure();
    let journal = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    let embedded = embed_levels(pure.clone(), vec![journal.clone()]);
    assert!(embedded.all_certified());
    assert_eq!(embedded.rank_vector(), vec![Some(0), Some(2)]);

    let declared = DeclaredLevel {
        classes: BTreeSet::new(),
        outward: false,
    };
    assert!(check_declared(&declared, &pure).is_ok());
    assert!(check_declared(&declared, &journal).is_err());
}
