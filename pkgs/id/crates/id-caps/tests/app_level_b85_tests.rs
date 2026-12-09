#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, CapSource, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared,
    embed_levels, integrate_levels, source_of,
};

#[test]
fn pure_level_is_covered_by_empty_declaration_and_has_no_rank() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(!pure.outward);
    assert!(pure.classes.is_empty());
    assert_eq!(pure.rank(), None);

    let declared = DeclaredLevel::default();
    assert!(check_declared(&declared, &pure).is_ok());
}

#[test]
fn check_declared_refuses_missing_input_class_or_outward_flag() {
    let derived = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: true,
        certified: true,
    };
    let declared = DeclaredLevel {
        classes: BTreeSet::new(),
        outward: false,
    };
    let refusal = check_declared(&declared, &derived).unwrap_err();
    assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
    assert!(refusal.missing.contains(&InputClass::Journal));
    assert!(refusal.missing_outward);
}

#[test]
fn integrate_and_embed_levels_propagate_classes_and_certification() {
    let a = AppLevel {
        classes: BTreeSet::from([InputClass::Declared]),
        outward: false,
        certified: true,
    };
    let b = AppLevel {
        classes: BTreeSet::from([InputClass::ExternalCaptures]),
        outward: true,
        certified: false,
    };
    let merged = integrate_levels(&a, &b);
    assert!(merged.outward);
    assert!(!merged.certified);
    assert_eq!(merged.classes.len(), 2);

    let embedded = embed_levels(a, vec![b]);
    assert!(!embedded.all_certified());
    assert_eq!(embedded.rank_vector().len(), 2);
    assert_eq!(source_of("nonexistent.cap.xyz"), CapSource::Unknown);
}
