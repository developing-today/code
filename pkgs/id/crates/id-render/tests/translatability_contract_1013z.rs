#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT,
    compare_platforms, degraded_cells, kinds_with_grade, lookup, platforms_with_grade,
    summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_validates_and_matches_declared_dimensions() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(CATALOGUE.len() * PlatformFamily::COUNT, TOTAL_CELL_COUNT);
}

#[test]
fn platform_family_round_trips_str_display_and_index() {
    for (expected_idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), expected_idx);
        let name = platform.as_str();
        assert_eq!(platform.to_string(), name);
        assert_eq!(PlatformFamily::parse(name), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {name}  ")),
            Some(platform)
        );
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
}

#[test]
fn per_platform_summaries_and_degradation_contracts_are_consistent() {
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.is_fully_native(), summary.degraded() == 0);

        let native_kinds = kinds_with_grade(platform, FidelityGrade::Native);
        assert_eq!(native_kinds.len(), summary.native);

        let degraded = degraded_cells(platform);
        assert_eq!(degraded.len(), summary.degraded());
        for (kind, cell) in degraded {
            assert_eq!(cell.platform, platform);
            assert!(cell.grade.requires_degradation_contract());
            assert!(
                cell.degradation_contract
                    .is_some_and(|c| !c.trim().is_empty()),
                "degraded cell ({kind}, {platform}) must carry a non-empty contract"
            );
        }

        for kind in native_kinds {
            let row = lookup(kind).unwrap();
            let cell = row.cell(platform);
            assert!(cell.grade.is_native());
            assert_eq!(cell.degradation_contract, None);
        }
    }
}

#[test]
fn compare_platforms_is_irreflexive_and_symmetric_and_universal_native_matches() {
    for a in PlatformFamily::ALL {
        assert!(compare_platforms(a, a).is_empty());
        for b in PlatformFamily::ALL {
            let ab = compare_platforms(a, b);
            let ba = compare_platforms(b, a);
            assert_eq!(ab.len(), ba.len());
            for ((ka, ga1, gb1), (kb, gb2, ga2)) in ab.iter().zip(ba.iter()) {
                assert_eq!(ka, kb);
                assert_eq!(ga1, ga2);
                assert_eq!(gb1, gb2);
                assert_ne!(ga1, gb1);
            }
        }
    }

    for kind in universally_native_kinds() {
        let row = lookup(kind).unwrap();
        assert!(row.is_universally_native());
        assert_eq!(row.worst_grade(), FidelityGrade::Native);
        assert_eq!(row.native_platforms().len(), PlatformFamily::COUNT);
        assert_eq!(
            platforms_with_grade(kind, FidelityGrade::Native).len(),
            PlatformFamily::COUNT
        );
    }
    assert!(platforms_with_grade("nonexistent-kind-1013z", FidelityGrade::Native).is_empty());
}
