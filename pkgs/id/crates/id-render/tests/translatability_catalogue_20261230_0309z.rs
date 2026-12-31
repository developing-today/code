//! Integration contract tests for [`id_render::translatability`].
//!
//! Verifies the 39x7 cross-platform component translatability catalogue
//! invariants: structural audit bijection, degradation-contract discipline,
//! per-platform parity summaries, `compare_platforms`, and `PlatformFamily`
//! parsing/indexing. Refs #7918.

use id_render::translatability::{
    CATALOGUE, FidelityGrade, PORTABLE_KIND_COUNT, PlatformFamily, TOTAL_CELL_COUNT, cell,
    compare_platforms, degradation_contract, degraded_cells, grade, kinds_with_grade, lookup,
    platforms_with_grade, summary_for_platform, universally_native_kinds, validate_catalogue,
};

#[test]
fn catalogue_audit_and_cell_totals_match_39_by_7_contract() {
    assert_eq!(validate_catalogue(), Ok(()));
    assert_eq!(CATALOGUE.len(), PORTABLE_KIND_COUNT);
    assert_eq!(
        PORTABLE_KIND_COUNT * PlatformFamily::COUNT,
        TOTAL_CELL_COUNT
    );
    assert_eq!(TOTAL_CELL_COUNT, 273);

    for (idx, &platform) in PlatformFamily::ALL.iter().enumerate() {
        assert_eq!(platform.index(), idx);
        assert_eq!(PlatformFamily::parse(platform.as_str()), Some(platform));
        assert_eq!(
            PlatformFamily::parse(&format!("  {}  ", platform.as_str())),
            Some(platform)
        );
        let summary = summary_for_platform(platform);
        assert_eq!(summary.total(), PORTABLE_KIND_COUNT);
        assert_eq!(summary.native + summary.degraded(), PORTABLE_KIND_COUNT);
        assert_eq!(degraded_cells(platform).len(), summary.degraded());
    }
    assert_eq!(PlatformFamily::parse("unknown-target"), None);
}

#[test]
fn every_cell_enforces_degradation_contract_iff_non_native() {
    for row in CATALOGUE {
        assert_eq!(lookup(row.kind), Some(row));
        for &platform in &PlatformFamily::ALL {
            let entry = cell(row.kind, platform);
            assert!(entry.is_some());
            if let Some(c) = entry {
                assert_eq!(c.platform, platform);
                assert_eq!(grade(row.kind, platform), Some(c.grade));
                assert_eq!(
                    degradation_contract(row.kind, platform),
                    c.degradation_contract
                );
                if c.grade.is_native() {
                    assert!(!c.grade.requires_degradation_contract());
                    assert_eq!(c.degradation_contract, None);
                } else {
                    assert!(c.grade.requires_degradation_contract());
                    assert!(c.degradation_contract.is_some_and(|s| !s.trim().is_empty()));
                }
            }
        }
    }
    assert_eq!(lookup("not-a-component"), None);
    assert_eq!(grade("not-a-component", PlatformFamily::Wasm), None);
    assert_eq!(
        degradation_contract("not-a-component", PlatformFamily::Gopher),
        None
    );
}

#[test]
fn cross_platform_parity_queries_highlight_link_bridges_and_universal_native_kinds() {
    let wasm_summary = summary_for_platform(PlatformFamily::Wasm);
    assert!(wasm_summary.is_fully_native());
    assert_eq!(wasm_summary.degraded(), 0);

    let universal = universally_native_kinds();
    assert_eq!(universal, vec!["text"]);

    // Media and interactive inputs use LinkBridge on Gemini and Gopher.
    assert_eq!(
        platforms_with_grade("image", FidelityGrade::LinkBridge),
        vec![PlatformFamily::Gemini, PlatformFamily::Gopher]
    );
    assert_eq!(
        platforms_with_grade("form", FidelityGrade::LinkBridge),
        vec![PlatformFamily::Gemini, PlatformFamily::Gopher]
    );
    assert!(
        kinds_with_grade(PlatformFamily::Gemini, FidelityGrade::LinkBridge).contains(&"button")
    );
    assert!(
        kinds_with_grade(PlatformFamily::Gopher, FidelityGrade::LinkBridge).contains(&"embed-slot")
    );

    // WebHtml vs Wasm differs strictly on zero-JS interactive shells (tabs, tab, embed-slot).
    let diffs = compare_platforms(PlatformFamily::WebHtml, PlatformFamily::Wasm);
    let diff_kinds: Vec<&str> = diffs.iter().map(|(kind, _, _)| *kind).collect();
    assert_eq!(diff_kinds, vec!["tabs", "tab", "embed-slot"]);
    for (_, web_grade, wasm_grade) in diffs {
        assert_eq!(web_grade, FidelityGrade::StructuredDegradation);
        assert_eq!(wasm_grade, FidelityGrade::Native);
    }
}
