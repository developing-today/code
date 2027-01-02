//! Contract tests for `id_render::translatability` (Refs #5855).

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_audit_and_dimensions_hold_across_all_platforms() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(PORTABLE_KIND_COUNT, 39);
    assert_eq!(PlatformFamily::COUNT, 7);
    assert_eq!(TOTAL_CELL_COUNT, 273);

    let mut grand_total = 0;
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        grand_total += summary.total();
    }
    assert_eq!(grand_total, TOTAL_CELL_COUNT);
}

#[test]
fn platform_family_and_fidelity_grade_helpers_are_consistent() {
    for (idx, platform) in PlatformFamily::ALL.into_iter().enumerate() {
        assert_eq!(platform.index(), idx);
        let label = platform.as_str();
        assert_eq!(PlatformFamily::parse(label), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {label}  ")),
            Some(platform)
        );
        assert_eq!(format!("{platform}"), label);
    }
    assert_eq!(PlatformFamily::parse(""), None);
    assert_eq!(PlatformFamily::parse("ios"), None);

    assert_eq!(
        FidelityGrade::ALL,
        [
            FidelityGrade::Native,
            FidelityGrade::StructuredDegradation,
            FidelityGrade::TextFallback,
            FidelityGrade::LinkBridge,
        ]
    );
    assert!(FidelityGrade::Native < FidelityGrade::StructuredDegradation);
    assert!(FidelityGrade::StructuredDegradation < FidelityGrade::TextFallback);
    assert!(FidelityGrade::TextFallback < FidelityGrade::LinkBridge);

    for g in FidelityGrade::ALL {
        assert_eq!(g.is_native(), g == FidelityGrade::Native);
        assert_eq!(g.requires_degradation_contract(), !g.is_native());
        assert_eq!(format!("{g}"), g.as_str());
    }
}

#[test]
fn lookup_cell_grade_and_degradation_contract_invariants_hold() {
    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        for platform in PlatformFamily::ALL {
            let c = row.cell(platform);
            assert_eq!(c.platform, platform);
            assert_eq!(cell(row.kind, platform), Some(c));
            assert_eq!(grade(row.kind, platform), Some(c.grade));

            let contract = degradation_contract(row.kind, platform);
            assert_eq!(contract, c.degradation_contract);
            if c.grade.is_native() {
                assert!(contract.is_none());
            } else {
                assert!(contract.is_some_and(|text| !text.trim().is_empty()));
            }
        }
    }

    for non_portable in ["conditional", "raw", "nonexistent", ""] {
        assert_eq!(lookup(non_portable), None);
        assert_eq!(cell(non_portable, PlatformFamily::WebHtml), None);
        assert_eq!(grade(non_portable, PlatformFamily::WebHtml), None);
        assert_eq!(
            degradation_contract(non_portable, PlatformFamily::WebHtml),
            None
        );
    }
}

#[test]
fn platform_summaries_degraded_cells_and_parity_queries_agree() {
    for platform in PlatformFamily::ALL {
        let summary = summary_for_platform(platform);
        assert_eq!(degraded_cells(platform).len(), summary.degraded());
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
    }

    assert!(summary_for_platform(PlatformFamily::Wasm).is_fully_native());
    assert!(degraded_cells(PlatformFamily::Wasm).is_empty());

    let native_gui_degraded: Vec<&str> = degraded_cells(PlatformFamily::NativeGui)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(native_gui_degraded, vec!["embed-slot"]);

    let web_degraded: Vec<&str> = degraded_cells(PlatformFamily::WebHtml)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(web_degraded, vec!["tabs", "tab", "embed-slot"]);

    assert_eq!(universally_native_kinds(), vec!["text"]);

    for row in CATALOGUE {
        assert_eq!(
            platforms_with_grade(row.kind, FidelityGrade::Native),
            row.native_platforms()
        );
    }

    let ab = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Gemini);
    let ba = compare_platforms(PlatformFamily::Gemini, PlatformFamily::WebHtml);
    assert_eq!(ab.len(), ba.len());
    for ((k1, g1a, g1b), (k2, g2b, g2a)) in ab.iter().zip(ba.iter()) {
        assert_eq!(k1, k2);
        assert_eq!(g1a, g2a);
        assert_eq!(g1b, g2b);
        assert_ne!(g1a, g1b);
    }
}
