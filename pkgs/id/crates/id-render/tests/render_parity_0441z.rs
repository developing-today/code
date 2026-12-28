//! Cross-platform component translatability catalogue parity tests for `id-render`.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT,
};

#[test]
fn platform_family_roundtrips_all_seven_targets_with_dense_indices() {
    assert_eq!(PlatformFamily::ALL.len(), PlatformFamily::COUNT);
    assert_eq!(
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT,
        TOTAL_CELL_COUNT
    );

    for (expected_idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), expected_idx);
        let name = platform.as_str();
        assert!(!name.is_empty());
        assert_eq!(PlatformFamily::parse(name), Some(platform));
    }
    assert_eq!(PlatformFamily::parse("unknown-platform-0441z"), None);
}

#[test]
fn catalogue_cells_enforce_degradation_contract_invariants_across_all_platforms() {
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);

    let mut total_cells = 0usize;
    for entry in CATALOGUE {
        let native_list = entry.native_platforms();
        if entry.is_universally_native() {
            assert_eq!(native_list.len(), PlatformFamily::COUNT);
            assert!(entry.worst_grade().is_native());
        }
        for platform in PlatformFamily::ALL {
            let cell = entry.cell(platform);
            total_cells += 1;
            if cell.grade.requires_degradation_contract() {
                assert!(!cell.grade.is_native());
            } else {
                assert!(cell.grade.is_native());
            }
        }
    }
    assert_eq!(total_cells, TOTAL_CELL_COUNT);

    for grade in FidelityGrade::ALL {
        assert!(!grade.as_str().is_empty());
        assert_eq!(grade.is_native(), !grade.requires_degradation_contract());
    }
}
