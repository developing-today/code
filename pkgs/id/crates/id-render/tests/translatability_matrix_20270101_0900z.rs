//! Integration tests for `id_render::translatability` 39x7 cross-platform catalogue.
//!
//! Refs #5855, #5851, #5852, #5853.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_validates_with_zero_audit_errors_and_exact_dimensions() {
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(validate_catalogue(), Ok(()));
}

#[test]
fn platform_family_round_trips_parse_as_str_display_and_index() {
    for (idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {}  ", platform.as_str())),
            Some(platform)
        );
        assert_eq!(platform.to_string(), platform.as_str());
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
    assert_eq!(PlatformFamily::parse(""), None);
}

#[test]
fn fidelity_grade_predicates_and_identifiers_are_consistent() {
    assert_eq!(FidelityGrade::ALL.len(), 4);
    for g in FidelityGrade::ALL {
        assert_eq!(g.is_native(), !g.requires_degradation_contract());
        assert!(!g.as_str().is_empty());
        assert_eq!(g.to_string(), g.as_str());
    }
    assert!(FidelityGrade::Native.is_native());
    assert!(!FidelityGrade::StructuredDegradation.is_native());
    assert!(!FidelityGrade::TextFallback.is_native());
    assert!(!FidelityGrade::LinkBridge.is_native());
}

#[test]
fn every_platform_summary_partitions_all_portable_kinds_and_matches_grade_queries() {
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        let total = summary.native
            + summary.structured_degradation
            + summary.text_fallback
            + summary.link_bridge;
        assert_eq!(total, PORTABLE_KIND_COUNT);

        assert_eq!(
            kinds_with_grade(platform, FidelityGrade::Native).len(),
            summary.native
        );
        assert_eq!(
            kinds_with_grade(platform, FidelityGrade::StructuredDegradation).len(),
            summary.structured_degradation
        );
        assert_eq!(
            kinds_with_grade(platform, FidelityGrade::TextFallback).len(),
            summary.text_fallback
        );
        assert_eq!(
            kinds_with_grade(platform, FidelityGrade::LinkBridge).len(),
            summary.link_bridge
        );

        let degraded = degraded_cells(platform);
        assert_eq!(degraded.len(), PORTABLE_KIND_COUNT - summary.native);
        for (kind, cell) in degraded {
            assert_eq!(cell.platform, platform);
            assert!(cell.grade.requires_degradation_contract());
            assert!(
                cell.degradation_contract
                    .is_some_and(|contract| !contract.trim().is_empty())
            );
            assert_eq!(grade(kind, platform), Some(cell.grade));
            assert_eq!(
                degradation_contract(kind, platform),
                cell.degradation_contract
            );
        }

        for kind in kinds_with_grade(platform, FidelityGrade::Native) {
            assert_eq!(grade(kind, platform), Some(FidelityGrade::Native));
            assert_eq!(degradation_contract(kind, platform), None);
        }
    }
}

#[test]
fn platform_comparisons_and_universally_native_queries_hold_invariants() {
    for platform in PlatformFamily::ALL {
        assert!(compare_platforms(platform, platform).is_empty());
    }

    let web_vs_gopher = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Gopher);
    let gopher_vs_web = compare_platforms(PlatformFamily::Gopher, PlatformFamily::WebHtml);
    assert_eq!(web_vs_gopher.len(), gopher_vs_web.len());
    for ((k1, g1a, g1b), (k2, g2a, g2b)) in web_vs_gopher.iter().zip(gopher_vs_web.iter()) {
        assert_eq!(k1, k2);
        assert_eq!(g1a, g2b);
        assert_eq!(g1b, g2a);
        assert_ne!(g1a, g1b);
    }

    for kind in universally_native_kinds() {
        assert_eq!(
            platforms_with_grade(kind, FidelityGrade::Native),
            PlatformFamily::ALL.to_vec()
        );
    }

    assert_eq!(grade("not-a-portable-kind", PlatformFamily::WebHtml), None);
    assert_eq!(
        degradation_contract("not-a-portable-kind", PlatformFamily::Gopher),
        None
    );
    assert!(platforms_with_grade("not-a-portable-kind", FidelityGrade::Native).is_empty());
}
