//! Integration tests for `id_render::translatability` 39x7 cross-platform matrix invariants.
//!
//! Refs #5855, #7918.

use id_render::translatability::{
    CATALOGUE, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell, degraded_cells, grade,
    lookup, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_passes_structural_audit_and_platform_roundtrips() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(CATALOGUE.len() * PlatformFamily::COUNT, TOTAL_CELL_COUNT);

    for (idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
}

#[test]
fn every_cell_obeys_native_versus_degradation_contract_invariant() {
    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        for platform in PlatformFamily::ALL {
            let entry = row.cell(platform);
            assert_eq!(entry.platform, platform);
            assert_eq!(cell(row.kind, platform), Some(entry));
            assert_eq!(grade(row.kind, platform), Some(entry.grade));

            if entry.grade.is_native() {
                assert!(!entry.grade.requires_degradation_contract());
                assert_eq!(entry.degradation_contract, None);
            } else {
                assert!(entry.grade.requires_degradation_contract());
                assert!(
                    entry
                        .degradation_contract
                        .is_some_and(|contract| !contract.trim().is_empty())
                );
            }
        }
    }
}

#[test]
fn platform_summaries_and_universally_native_kinds_are_consistent() {
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        let degraded = degraded_cells(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.degraded(), degraded.len());
        assert_eq!(summary.is_fully_native(), degraded.is_empty());
    }

    let universal = universally_native_kinds();
    for kind in universal {
        let row = lookup(kind);
        assert!(row.is_some_and(
            id_render::translatability::ComponentTranslatability::is_universally_native
        ));
    }
}
