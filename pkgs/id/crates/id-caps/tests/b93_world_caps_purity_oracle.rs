#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;

use id_caps::used_caps::UsedCaps;
use id_caps::world_caps::{
    ImpurityKind, PROVIDER_REGISTRY, PurityClass, PurityLevel, derive_purity_level,
};

#[test]
fn purity_level_lattice_order_wire_round_trip_and_join_laws() {
    let all = [
        PurityLevel::L1Pure,
        PurityLevel::L2ReproducibleWithDeps,
        PurityLevel::L3JournalPure,
        PurityLevel::L4GraphContained,
        PurityLevel::L5FetchImpure,
        PurityLevel::L6GathererPipeline,
        PurityLevel::UnscopedImpure,
    ];

    for (idx, &level) in all.iter().enumerate() {
        assert_eq!(usize::from(level.ordinal()), idx + 1);
        assert_eq!(PurityLevel::from_wire_name(level.wire_name()), Some(level));
        assert_eq!(level.join(PurityLevel::L1Pure), level);
        assert_eq!(level.join(level), level);
        assert_eq!(level.join(PurityLevel::UnscopedImpure), PurityLevel::UnscopedImpure);
        assert_eq!(level.is_certified(), level != PurityLevel::UnscopedImpure);
    }
    assert_eq!(PurityLevel::from_wire_name("impure"), Some(PurityLevel::UnscopedImpure));
    assert_eq!(PurityLevel::from_wire_name("invalid_level"), None);
}

#[test]
fn legacy_purity_class_and_fail_closed_registry_lookup() {
    assert!(PurityLevel::L1Pure.to_legacy_class().is_pure());
    assert_eq!(PurityLevel::L1Pure.to_legacy_class().impurity_kind(), None);
    assert_eq!(
        PurityLevel::UnscopedImpure.to_legacy_class(),
        PurityClass::Impure(ImpurityKind::Unknown)
    );

    assert_eq!(
        PROVIDER_REGISTRY.purity_for_name("nonexistent.cap"),
        PurityClass::Impure(ImpurityKind::Unknown)
    );
    assert_eq!(
        PROVIDER_REGISTRY.min_purity_level_for_name("*"),
        PurityLevel::UnscopedImpure
    );
}

#[test]
fn derive_purity_level_distinguishes_certified_empty_from_uncertified_scan() {
    let pure_scan = UsedCaps::certified_scan(BTreeSet::new());
    assert_eq!(derive_purity_level(&pure_scan, &PROVIDER_REGISTRY), PurityLevel::L1Pure);

    let uncertified = UsedCaps::uncertified_scan(BTreeSet::new());
    assert_eq!(
        derive_purity_level(&uncertified, &PROVIDER_REGISTRY),
        PurityLevel::UnscopedImpure
    );
}
