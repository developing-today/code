#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use id_caps::app_level::{
    AppLevel, DECLARED_LEVEL_UNCOVERED, DeclaredLevel, InputClass, check_declared, derive_level,
    embed_levels, integrate_levels, source_of,
};
use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::PROVIDER_REGISTRY;

#[test]
fn app_level_union_coverage_embed_and_integrate() {
    let pure = AppLevel::pure();
    assert!(pure.certified);
    assert!(!pure.outward);
    assert!(pure.classes.is_empty());

    let local = AppLevel {
        classes: BTreeSet::from([InputClass::Journal]),
        outward: false,
        certified: true,
    };
    let integrated = integrate_levels(&pure, &local);
    assert!(integrated.classes.contains(&InputClass::Journal));
    assert!(integrated.covers(&pure));
    assert!(!pure.covers(&integrated));

    let embedded = embed_levels(pure.clone(), vec![local.clone()]);
    assert!(embedded.all_certified());
    assert_eq!(embedded.rank_vector().len(), 2);

    let declared_pure = DeclaredLevel {
        classes: BTreeSet::new(),
        outward: false,
    };
    check_declared(&declared_pure, &pure).unwrap();
    let refusal = check_declared(&declared_pure, &local).unwrap_err();
    assert_eq!(refusal.code, DECLARED_LEVEL_UNCOVERED);
    assert!(refusal.missing.contains(&InputClass::Journal));
}

#[test]
fn derive_level_from_used_caps_and_source_of() {
    let _src = source_of("time.now");
    let used = UsedCaps::new(
        BTreeSet::new(),
        false,
        BTreeSet::from(["main".to_owned()]),
        false,
        BTreeSet::new(),
    )
    .unwrap();
    let derived = derive_level(&used, &PROVIDER_REGISTRY);
    assert!(!derived.certified);
    assert!(derived.classes.is_empty());
    assert!(!derived.outward);
}
