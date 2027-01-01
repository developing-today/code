//! Cross-platform contract tests for `id_render::translatability`.
//!
//! Verifies catalogue bijection (`39 x 7 = 273` cells), `PlatformFamily`
//! parsing/indexing, `GradeSummary` conservation, `degraded_cells` and
//! `degradation_contract` consistency, `universally_native_kinds`,
//! `compare_platforms` symmetry, and unknown-kind lookups.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_dimensions_and_audit_hold() {
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(validate_catalogue(), Ok(()));
}

#[test]
fn platform_family_round_trip_and_indexing() {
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
fn summary_conservation_and_degradation_contracts() {
    let mut total_cells = 0usize;
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        total_cells += summary.total();

        let degraded = degraded_cells(platform);
        assert_eq!(degraded.len(), summary.degraded());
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
        for (kind, pf) in degraded {
            assert!(!pf.grade.is_native());
            let contract = degradation_contract(kind, platform);
            assert!(contract.is_some());
            assert_eq!(contract, pf.degradation_contract);
            if let Some(text) = contract {
                assert!(!text.trim().is_empty());
            }
        }
    }
    assert_eq!(total_cells, TOTAL_CELL_COUNT);
}

#[test]
fn lookups_universally_native_and_platform_comparison_symmetry() {
    assert!(lookup("no-such-kind").is_none());
    assert!(cell("no-such-kind", PlatformFamily::WebHtml).is_none());
    assert!(grade("no-such-kind", PlatformFamily::Wasm).is_none());
    assert!(degradation_contract("no-such-kind", PlatformFamily::Gemini).is_none());
    assert!(platforms_with_grade("no-such-kind", FidelityGrade::Native).is_empty());

    let universal = universally_native_kinds();
    for kind in universal {
        let native_platforms = platforms_with_grade(kind, FidelityGrade::Native);
        assert_eq!(native_platforms.len(), PlatformFamily::COUNT);
        for platform in PlatformFamily::ALL {
            assert_eq!(grade(kind, platform), Some(FidelityGrade::Native));
            assert_eq!(degradation_contract(kind, platform), None);
        }
    }

    // Comparing a platform with itself yields zero diffs.
    assert!(compare_platforms(PlatformFamily::WebHtml, PlatformFamily::WebHtml).is_empty());

    // Comparing two platforms is antisymmetric across grades.
    let fwd = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Gopher);
    let rev = compare_platforms(PlatformFamily::Gopher, PlatformFamily::WebHtml);
    assert_eq!(fwd.len(), rev.len());
    for ((k1, a1, b1), (k2, a2, b2)) in fwd.iter().zip(rev.iter()) {
        assert_eq!(k1, k2);
        assert_eq!(a1, b2);
        assert_eq!(b1, a2);
        assert_ne!(a1, b1);
    }
}
