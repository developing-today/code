//! Regression tests for the 39x7 cross-platform component translatability
//! catalogue in `id-render` (#5855, #7918).

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    degradation_contract, degraded_cells, grade, lookup, summary_for_platform, validate_catalogue,
};

#[test]
fn catalogue_passes_full_audit_and_matches_39x7_dimensions() {
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(TOTAL_CELL_COUNT, 39 * 7);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(validate_catalogue(), Ok(()));
}

#[test]
fn platform_family_round_trips_str_parse_index_and_display() {
    for (expected_idx, family) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(family.index(), expected_idx);
        let kebab = family.as_str();
        assert_eq!(family.to_string(), kebab);
        assert_eq!(PlatformFamily::parse(kebab), Some(family));
        assert_eq!(PlatformFamily::parse(&format!("  {kebab}\n")), Some(family));
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
    assert_eq!(PlatformFamily::parse(""), None);
}

#[test]
fn every_cell_obeys_native_vs_degradation_contract_invariant() {
    assert_eq!(
        FidelityGrade::ALL.map(FidelityGrade::as_str),
        [
            "native",
            "structured-degradation",
            "text-fallback",
            "link-bridge",
        ]
    );
    assert!(FidelityGrade::Native.is_native());
    assert!(!FidelityGrade::Native.requires_degradation_contract());
    for non_native in [
        FidelityGrade::StructuredDegradation,
        FidelityGrade::TextFallback,
        FidelityGrade::LinkBridge,
    ] {
        assert!(!non_native.is_native());
        assert!(non_native.requires_degradation_contract());
    }

    for entry in CATALOGUE {
        assert_eq!(lookup(entry.kind), Some(entry));
        for family in PlatformFamily::ALL {
            let c = entry.cell(family);
            assert_eq!(c.platform, family);
            assert_eq!(cell(entry.kind, family), Some(c));
            assert_eq!(grade(entry.kind, family), Some(c.grade));
            assert_eq!(
                degradation_contract(entry.kind, family),
                c.degradation_contract
            );
            if c.grade.is_native() {
                assert!(c.degradation_contract.is_none());
            } else {
                assert!(
                    c.degradation_contract
                        .is_some_and(|contract| !contract.trim().is_empty())
                );
            }
        }
    }
    assert!(lookup("nonexistent-element-kind").is_none());
}

#[test]
fn platform_summaries_match_catalogue_counts_and_degraded_cells() {
    for family in PlatformFamily::ALL {
        let summary = summary_for_platform(family);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(
            summary.native + summary.degraded(),
            PORTABLE_KIND_COUNT
        );
        assert_eq!(summary.degraded(), degraded_cells(family).len());
        assert_eq!(summary.is_fully_native(), summary.degraded() == 0);
    }
}
