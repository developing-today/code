//! Additive cross-platform `semantic/1` component translatability matrix
//! invariant tests for `id-render` (`Refs #5855`, `Refs #7918`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, lookup, platforms_with_grade,
    summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_passes_structural_bijection_and_dimension_checks() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(
        TOTAL_CELL_COUNT,
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT
    );

    for (idx, &platform) in PlatformFamily::ALL.iter().enumerate() {
        assert_eq!(platform.index(), idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(platform.to_string(), platform.as_str());
    }
    assert_eq!(PlatformFamily::parse("unknown-platform"), None);
    assert_eq!(lookup("nonexistent-semantic-kind"), None);
    assert_eq!(
        cell("nonexistent-semantic-kind", PlatformFamily::WebHtml),
        None
    );
    assert_eq!(
        grade("nonexistent-semantic-kind", PlatformFamily::WebHtml),
        None
    );
    assert_eq!(
        degradation_contract("nonexistent-semantic-kind", PlatformFamily::WebHtml),
        None
    );
}

#[test]
fn every_platform_summary_and_degradation_contract_is_consistent() {
    for &platform in &PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);

        let degraded = degraded_cells(platform);
        assert_eq!(summary.degraded(), degraded.len());

        for (kind, entry) in degraded {
            assert_eq!(entry.platform, platform);
            assert_ne!(entry.grade, FidelityGrade::Native);
            let contract = entry
                .degradation_contract
                .expect("every degraded cell must declare a named degradation contract");
            assert!(!contract.trim().is_empty());
            assert_eq!(degradation_contract(kind, platform), Some(contract));
        }

        for row in CATALOGUE {
            let entry = cell(row.kind, platform).expect("catalogue kind must resolve");
            assert_eq!(grade(row.kind, platform), Some(entry.grade));
            if entry.grade == FidelityGrade::Native {
                assert_eq!(entry.degradation_contract, None);
            } else {
                assert!(entry.degradation_contract.is_some());
            }
        }
    }
}

#[test]
fn universally_native_kinds_and_platform_comparison_are_coherent() {
    let universal = universally_native_kinds();
    assert!(!universal.is_empty());
    for kind in &universal {
        let native_platforms = platforms_with_grade(kind, FidelityGrade::Native);
        assert_eq!(native_platforms.len(), PlatformFamily::COUNT);
    }

    for &platform in &PlatformFamily::ALL {
        assert!(compare_platforms(platform, platform).is_empty());
    }

    let html_vs_gopher = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Gopher);
    let gopher_vs_html = compare_platforms(PlatformFamily::Gopher, PlatformFamily::WebHtml);
    assert_eq!(html_vs_gopher.len(), gopher_vs_html.len());
    for ((k1, a1, b1), (k2, a2, b2)) in html_vs_gopher.iter().zip(gopher_vs_html.iter()) {
        assert_eq!(k1, k2);
        assert_eq!(a1, b2);
        assert_eq!(b1, a2);
    }
}
