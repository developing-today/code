//! Contract tests for `id_render::translatability` 39x7 catalogue parity (Refs #5855).

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_dimensions_audit_and_platform_parsing_hold() {
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 273);
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert!(validate_catalogue().is_ok());

    for (idx, platform) in PlatformFamily::ALL.iter().copied().enumerate() {
        assert_eq!(platform.index(), idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(format!("{platform}"), platform.as_str());
    }
    assert_eq!(
        PlatformFamily::parse("  web-html  "),
        Some(PlatformFamily::WebHtml)
    );
    assert_eq!(PlatformFamily::parse("unknown-target"), None);

    assert_eq!(FidelityGrade::ALL.len(), 4);
    assert!(FidelityGrade::Native.is_native());
    assert!(!FidelityGrade::Native.requires_degradation_contract());
    for g in [
        FidelityGrade::StructuredDegradation,
        FidelityGrade::TextFallback,
        FidelityGrade::LinkBridge,
    ] {
        assert!(!g.is_native());
        assert!(g.requires_degradation_contract());
        assert_eq!(format!("{g}"), g.as_str());
    }
}

#[test]
fn platform_summaries_degradation_contracts_and_comparisons_are_consistent() {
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
        for (kind, c) in degraded {
            assert_eq!(c.platform, platform);
            assert!(c.grade.requires_degradation_contract());
            assert!(c.degradation_contract.is_some_and(|s| !s.trim().is_empty()));
            assert_eq!(grade(kind, platform), Some(c.grade));
            assert_eq!(degradation_contract(kind, platform), c.degradation_contract);
        }

        for kind in kinds_with_grade(platform, FidelityGrade::Native) {
            assert_eq!(degradation_contract(kind, platform), None);
        }

        assert!(compare_platforms(platform, platform).is_empty());
    }

    let web_vs_gopher = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Gopher);
    let gopher_vs_web = compare_platforms(PlatformFamily::Gopher, PlatformFamily::WebHtml);
    assert_eq!(web_vs_gopher.len(), gopher_vs_web.len());
    for ((k1, a1, b1), (k2, b2, a2)) in web_vs_gopher.iter().zip(gopher_vs_web.iter()) {
        assert_eq!(k1, k2);
        assert_eq!(a1, a2);
        assert_eq!(b1, b2);
    }

    let universal = universally_native_kinds();
    assert!(!universal.is_empty());
    for kind in universal {
        assert_eq!(
            platforms_with_grade(kind, FidelityGrade::Native),
            PlatformFamily::ALL.to_vec()
        );
    }

    assert!(lookup("not-a-kind").is_none());
    assert!(cell("not-a-kind", PlatformFamily::WebHtml).is_none());
    assert!(grade("not-a-kind", PlatformFamily::WebHtml).is_none());
    assert!(degradation_contract("not-a-kind", PlatformFamily::WebHtml).is_none());
    assert!(platforms_with_grade("not-a-kind", FidelityGrade::Native).is_empty());
}
