//! AppLevel set-union composition, fail-closed uncertified coverage, and
//! embed-level rank-vector tests for `id-caps` (Refs #4403, Refs #3447).

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, embed_levels,
    integrate_levels,
};

#[test]
fn app_level_union_coverage_and_fail_closed_uncertified_rules() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(!pure.outward);
    assert_eq!(pure.rank(), Some(0));

    let journal = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    let external = AppLevel {
        classes: BTreeSet::from([InputClass::ExternalCaptures]),
        outward: true,
        certified: true,
    };

    let combined = integrate_levels(&journal, &external);
    assert!(combined.certified);
    assert!(combined.outward);
    assert!(combined.classes.contains(&InputClass::Journal));
    assert!(combined.classes.contains(&InputClass::ExternalCaptures));
    assert_eq!(combined.rank(), Some(InputClass::ExternalCaptures.rank()));

    // Declared level covering both classes and outward effects passes.
    let declared_ok = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures]),
        outward: true,
    };
    assert!(check_declared(&declared_ok, &combined).is_ok());

    // Declared level missing outward effect fails with DECLARED_LEVEL_UNCOVERED.
    let declared_missing_outward = DeclaredLevel {
        classes: BTreeSet::from([InputClass::Journal, InputClass::ExternalCaptures]),
        outward: false,
    };
    let refusal = check_declared(&declared_missing_outward, &combined);
    assert!(matches!(
        refusal,
        Err(ref r) if r.code == DECLARED_LEVEL_UNCOVERED && r.missing_outward
    ));

    // Uncertified derived level fails closed: no rank and nothing covers it.
    let uncertified = AppLevel {
        classes: BTreeSet::new(),
        outward: false,
        certified: false,
    };
    assert_eq!(uncertified.rank(), None);
    assert!(!declared_ok.as_level().covers(&uncertified));

    let embedded = embed_levels(pure, vec![journal, uncertified]);
    assert!(!embedded.all_certified());
    assert_eq!(embedded.rank_vector(), vec![Some(0), Some(2), None]);
}
