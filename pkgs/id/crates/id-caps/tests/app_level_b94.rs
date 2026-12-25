#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};

#[test]
fn pure_level_is_certified_and_covered_by_empty_declaration() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(!pure.outward);
    assert!(pure.classes.is_empty());

    let declared = DeclaredLevel::default();
    assert!(check_declared(&declared, &pure).is_ok());
    assert_eq!(source_of("nonexistent.cap.b94"), CapSource::Unknown);
}

#[test]
fn union_and_integrate_propagate_classes_outward_and_certification() {
    let a = AppLevel {
        classes: BTreeSet::from([InputClass::Declared]),
        outward: false,
        certified: true,
    };
    let b = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: true,
        certified: false,
    };
    let merged = integrate_levels(&a, &b);
    assert!(merged.classes.contains(&InputClass::Declared));
    assert!(merged.classes.contains(&InputClass::Journal));
    assert!(merged.outward);
    assert!(!merged.certified);
    assert_eq!(merged.rank(), None);
}

#[test]
fn check_declared_refuses_missing_classes_and_outward_flag() {
    let declared = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Declared]),
        outward: false,
    };
    let derived = AppLevel {
        classes: BTreeSet::from([InputClass::Declared, InputClass::ExternalCaptures]),
        outward: true,
        certified: true,
    };
    let err = check_declared(&declared, &derived).unwrap_err();
    assert_eq!(err.code, DECLARED_LEVEL_UNCOVERED);
    assert!(err.missing.contains(&InputClass::ExternalCaptures));
    assert!(err.missing_outward);

    let embedded = embed_levels(declared.as_level(), vec![AppLevel::pure()]);
    assert!(embedded.all_certified());
    assert_eq!(embedded.rank_vector().len(), 2);
}
