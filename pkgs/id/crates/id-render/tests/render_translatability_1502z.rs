//! Integration tests for `id_render::translatability` cross-platform component
//! catalogue invariants, platform parsing, and degradation contracts
//! (`Refs #5855`, `#7918`).

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    degradation_contract, grade, lookup, summary_for_platform, universally_native_kinds,
    validate_catalogue,
};

#[test]
fn catalogue_audit_and_dimensions_hold_across_all_seven_platforms() {
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(
        TOTAL_CELL_COUNT,
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT
    );
    assert_eq!(validate_catalogue(), Ok(()));

    for (expected_idx, family) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(family.index(), expected_idx);
        assert_eq!(PlatformFamily::parse(family.as_str()), Some(family));
        let summary = summary_for_platform(family);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
}

#[test]
fn every_non_native_cell_declares_named_degradation_and_native_cells_carry_none() {
    let universal = universally_native_kinds();
    assert!(!universal.is_empty());

    for entry in CATALOGUE {
        assert_eq!(lookup(entry.kind), Some(entry));
        for family in PlatformFamily::ALL {
            let Some(c) = cell(entry.kind, family) else {
                assert!(false, "missing cell for {}", entry.kind);
                return;
            };
            assert_eq!(grade(entry.kind, family), Some(c.grade));
            if c.grade == FidelityGrade::Native {
                assert_eq!(degradation_contract(entry.kind, family), None);
            } else {
                let contract = degradation_contract(entry.kind, family);
                assert!(
                    contract.is_some_and(|text| !text.trim().is_empty()),
                    "non-native cell ({}, {}) must declare a degradation contract",
                    entry.kind,
                    family.as_str()
                );
            }
        }
    }
}
